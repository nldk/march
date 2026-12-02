# Studio Part 3, Track 1 — National Spirit Editor Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `march-studio-spirit::SpiritView`: a national spirit drawn like the
game's idea tooltip (icon, name, description, modifiers coloured good/bad by
the game's convention), click-to-edit name and description, an icon picker
(game `GFX_idea_*` + the mod's `icons/ideas/`), the Inspector's modifier rows
and grouped picker, conditions, on add/on remove effects and a "Used by" list;
opened from the Hierarchy as a scene tab.

**Architecture:** Same three layers as the event editor (track 6).
(1) Data: `ModifierDef.good_when` (pack `[[modifier]]`, additive, default
"higher") and `TooltipTemplate` fields (additive) filled by
`Hoi4Visuals::spirit_tooltip()` from 1.20 `interface/core.gfx` (tooltip text
colours `G`/`R`/`Y`/`H`) and the idea icon size (60 × 68,
`gfx/interface/ideas/*.dds`). (2) Headless: `model.rs` (spirit read from its
document: fields, clauses, blocks, modifier lines with spans), `tone.rs`
(good/bad/neutral from value sign + `good_when`), `ops.rs` (gestures →
`EditOp`), `used_by.rs` (references from `CheckOutput.symbols`, classified
adds / removes / checks from the enclosing call). (3) egui: `SpiritView`
against a `SpiritHost` trait (implemented for `StudioCtx`, faked in tests).

**Tech Stack:** Rust 2024, egui 0.37, egui_kittest (wgpu) for view tests and
screenshots; march-hoi4/driver/build as dev-dependencies.

**Spec:** `docs/superpowers/specs/2026-12-02-march-studio-part3-design.md`,
Track 1 in `docs/superpowers/plans/2026-12-02-march-studio-part3.md`.

## Global constraints
- No `hoi4` in core `src/` (march-studio-spirit, march-gamepack, march-studio).
- Additive changes only outside the crate: `ModifierDef.good_when`,
  `TooltipTemplate` fields, `Hoi4Visuals` spirit entries, shell seam
  (`SceneKind::Spirit`, `StudioPackInfo::spirit_keyword`).
- Edits are `EditOp`s; game files are read at runtime, never copied.
- `CARGO_BUILD_JOBS=3`.

## Decisions

| Gesture | EditOp |
|---|---|
| name / desc text | `SetField { field, value: Some(quoted) }`; empty desc → `None` |
| icon picked | `SetField { field: "picture", value: Some(ident) }`; the default → `None` |
| modifier value edited in the preview | `ReplaceText` over the value's span |
| modifier removed (preview ×) | `ReplaceText` removing its line; the last one: `SetBlock { body: None }` |
| modifier added (preview "+") | `ReplaceText` inserting a line after the last statement (same indent); no block yet: `SetBlock` |
| modifier rows in the side panel | the Inspector's list (its own ops) |
| conditions / effects | Inspector lists (their own ops) |

Tone: value > 0 and `good_when = higher` → good; < 0 → bad; `lower` inverts;
`neutral` or 0 → neutral. Colours from the template (game `G` 0,159,3;
`R` 255,50,50; `Y` 255,189,0), drawn on the tooltip's dark background.

## Tasks
- [x] 1. `good_when` in `ModifierDef` (+ serde test) and values for every
  overlay modifier; heuristic for documentation-generated ones in
  march-hoi4 `docs.rs`. Test `modifier_sign_follows_game_convention`.
- [x] 2. `TooltipTemplate` fields; `Hoi4Visuals::spirit_tooltip`,
  `sprite_name("spirit","picture")` → `GFX_idea_…`, catalog folder
  `gfx/interface/ideas/`. Tests in march-hoi4.
- [x] 3. `model.rs` + tests (fields, clauses, blocks, modifier lines/spans,
  survives broken neighbours).
- [x] 4. `ops.rs` + tests (name/desc/icon/modifier add/remove/value), applied
  by the real `Workspace` in an integration test.
- [x] 5. `used_by.rs` + test from a checked sample (focus adds, decision
  removes, event checks).
- [x] 6. `host.rs` (`SpiritHost`, StudioCtx impl with Inspector lists and
  `sprite_names`), `view.rs`: preview, icon picker modal, side panel
  (modifiers, conditions, effects, settings, used by). kittest view tests.
- [x] 7. Shell: `SceneKind::Spirit`, seams entry, `OpenDecl` choice, tab icon.
- [x] 8. Screenshots (both themes, with/without game) → review → polish.
- [ ] 9. Merge main, full test/clippy/fmt, commit.
