# Studio Part 3, Track 3: Character Editor — Plan

> **For agentic workers:** executed inline (superpowers:executing-plans), TDD per task.

**Goal:** A scene tab for `character` declarations: an in-game-style character card
(portrait, name, roles with key data, trait chips) plus a side panel to edit the
portrait, roles (toggles with settings), traits (picker filtered by role), start
settings and "recruited by / used in".

**Architecture:** `crates/march-studio-character` follows the event editor:
`model` reads the character from the current text every frame through the
Inspector's `Doc` (which already understands unnamed `role { … }` children),
`ops` turns gestures into `EditOp`s (role fields are text rewrites via
`march_studio_inspector::model::edit::unnamed_set`), `traits` offers game traits
(`GameData` enum objects, filtered by a `roles` property the pack sets) and the
mod's own trait declarations, `portrait` lists game portraits (pack
`sprite_catalog`) and imports PNGs into `icons/<portrait dir>/`, `CharacterHost`
abstracts the Studio (tests use a fake). The HOI4 look comes from
`Visuals::character_card()` (template extended additively).

**Spec:** `docs/superpowers/specs/2026-12-02-march-studio-part3-design.md`
(Track 3 of `2026-12-02-march-studio-part3.md`).

## Tasks

1. **Visuals template** — extend `CharacterCardTemplate` additively (construct,
   name/portrait/gender fields, `portrait_icons` folder, frame/paper/ink colours,
   `roles: Vec<RoleCard>` with label, glyph hint, summary fields, trait field).
   HOI4 `character_card()` (portrait 156 × 210 as `gfx/leaders`), portrait as a
   sprite field (`GFX_` prefix) with a `gfx/leaders/` catalog (no `_small`).
   Test: hoi4 template + catalog filter.
2. **Pack data** — `portraits` icon group (`icons/portraits/x.png` →
   `gfx/leaders/{mod_id}/…`, `GFX_<mod>__x`), trait objects get `roles`
   (role constructs a trait applies to: unit leader `type`, country-leader /
   advisor use in `common/characters`) and English names. Tests in march-hoi4.
3. **Model** (`model.rs`) — `CharacterModel::read(text, path, schemas)`: name,
   portrait, gender, for tag, recruit/promote, roles (keyword, path, fields,
   traits). Tests on `examples/valid/character_basic.march`.
4. **Ops** (`ops.rs`) — `set_name`, `set_field`, `toggle_role` (add with required
   fields / remove), `set_role_field`, `add_trait`/`remove_trait`,
   `set_portrait`. Tests: role toggle ops round-trip and parse.
5. **Traits** (`traits.rs`) — `trait_options(role, schema, game, mod decls)`;
   test `trait_picker_filters_by_role`.
6. **Portraits** (`portrait.rs`) — `portrait_sprite` (mod PNG path or pack
   sprite name), `import_png(project_root, dir, src)` → copied file + op;
   tests `portrait_drop_copies_file_and_writes_reference`,
   `missing_portrait_uses_placeholder` (view test).
7. **Used by** — reuse `march_studio_event::fired_by` over symbols.
8. **View** — card preview + side panel (portrait picker modal with search
   and drop zone, roles, traits, start, used-in); kittest tests; screenshots in
   both themes (`target/studio-screens/character-*.png`), reviewed and iterated.
9. **Shell** — `SceneKind::Character`, `character_keyword` in
   `StudioPackInfo`, open on double-click, tab icon, seam entry.
10. **Finish** — merge main, workspace tests, clippy, fmt.
