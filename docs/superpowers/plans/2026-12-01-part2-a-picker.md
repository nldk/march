# Studio Part 2 — Agent A: Map Picker Modal Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The modal map picker that answers a `PickRequest` (state/province/country, single or list) with `EditOp`s, plus the shell hook that opens it.

**Architecture:** `march-studio-map::picker` holds `MapPicker` (state + UI) around an embedded `MapView` in a new "picker mode" (clicks reported, many marked provinces, dimmed provinces); `Catalog` (searchable candidates from a `Map` or, without an install, from the project's sources); `Constraint` (a small parser/evaluator for `owner == BEL`-style conditions with a seam for agent E's evaluator). `PickerHost` owns the open picker and map loading so the shell adds one field and one call. Name comments are formatted by `march_studio_ui::pick` so every requester writes the same text.

**Tech Stack:** Rust 2024, egui 0.37 (`egui::Modal`), egui_kittest, march-map, march-edit.

**Spec:** `docs/superpowers/specs/2026-12-01-march-studio-part2-map-design.md` (§2 Map picker, §8), parent plan `docs/superpowers/plans/2026-12-01-march-studio-part2.md`.

## Global Constraints
- Values: `State(6)`, `Province(1234)`, bare tags `BEL`; name comment `// Flanders` when the value ends the line, else `/* Flanders */`; lists `[State(6) /* Flanders */, State(34) /* Wallonia */]`; provinces named `Flanders, province 1234`.
- Core crate game-agnostic (no `hoi4` in `src/`); data only from `march-map`.
- Without an install the picker is a searchable list (`picker_without_install_is_a_list`).
- Picker items come from the same map data as the map tab; hover/pick via `pick::pick` (seam + tiny islands).
- Pinned types in `march-studio-ui` are not changed, only added to.

## Review Focus
1. Multi pick: order preserved, no duplicates, click toggles → `multi_pick_writes_list`.
2. No install → list, typed id/tag still pickable → `picker_without_install_is_a_list`.
3. Clicking across the east–west seam and on a 1-px island picks through the picker → `picker_picks_across_seam`, `picker_picks_tiny_island`.
4. `current` preselected (single and list) → `current_is_preselected`.
5. Cancel / Esc writes nothing → `cancel_produces_no_edits`; constraint rejects a non-matching pick with a reason → `constraint_rejects_with_reason`.

---

### Task 1: Name comments (`march-studio-ui/src/pick.rs`)
- Produces: `PickNames { states, provinces, countries }` (`HashMap`s), `pick::with_names(names: &PickNames, f) -> R` (thread-local while `on_pick` runs), `pick::name_of(PickedItem) -> Option<String>`, `Picked::to_march(&self, ends_line: bool) -> String`.
- Tests: `single_state_ends_line_uses_line_comment`, `mid_line_uses_block_comment`, `list_uses_block_comments`, `no_names_no_comment`, `comment_terminator_in_name_is_escaped`.

### Task 2: `MapView` picker mode (`view.rs`, additive)
- Produces: `MapView::set_marked(Vec<ProvinceId>)`, `set_dimmed(Option<Vec<bool>>)`, `set_pick_mode(bool)`, `take_clicked() -> Option<ProvinceId>`, `fly_to(&[ProvinceId])`.
- Tests (tests/view.rs): `pick_mode_reports_clicks_without_selecting`, `marked_and_dimmed_reach_tables`.

### Task 3: `Catalog` + `Constraint` (`picker/catalog.rs`, `picker/constraint.rs`)
- `Catalog::from_map(&Map)`, `Catalog::from_sources(texts)`, `search(kind, query, only_tag) -> Vec<Hit>`; numeric query → id, else name/tag/key, exact > prefix > substring.
- `Constraint::parse(&str) -> Result<Constraint, String>` (`owner|controller|tag|state|id` `==`/`!=` value, `&&`, `||`, `!`, parens, `has_core(TAG)`), `eval(&Map, &Candidate) -> bool`, `explain`; `ConstraintEval` seam (`Box<dyn Fn(&Map, &Candidate) -> Option<bool>>`).
- Tests: `search_by_id_name_and_tag`, `constraint_owner`, `unsupported_constraint_is_not_enforced`.

### Task 4: `MapPicker` modal (`picker/mod.rs`)
- `MapPicker::open(PickRequest) -> MapPicker`; `ui(&mut self, ctx, map: PickerMap<'_>) -> Option<PickOutcome>`; `PickOutcome::{Chosen(Vec<EditOp>), Cancelled}`; test hooks `chosen()`, `click_province(id)`.
- Tests (tests/picker.rs): Review Focus 1–5.

### Task 5: `PickerHost` + shell
- `PickerHost::frame(&mut self, ctx, picker: &mut Picker, ws: &mut Workspace, toasts: &mut Toasts)`, `is_open()`, `set_map(Arc<Map>)`.
- Shell: field on `ProjectState`, one call per frame, `modal_open` respects it.
- Test: `chosen_edits_are_applied_and_errors_toast`.

### Task 6: Screenshots (ignored test) state / province / multi / no-install, both themes → `target/studio-screens/picker_*.png`.
