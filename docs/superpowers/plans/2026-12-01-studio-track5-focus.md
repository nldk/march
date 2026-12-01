# Studio Track 5 — Focus Tree Editor + `@layout(dx:, dy:)` Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A custom-drawn, editable focus tree canvas (`march-studio-focus`) whose positions are exactly the HOI4 pack's layout, plus the offset form `@layout(dx:, dy:)` so dragging one focus never moves another.

**Architecture:** The canvas never lays anything out itself: it asks the pack (`GamePack::preview`) for a `TreePreview` of the tree's `IrDecl` from the latest check, and re-asks on a locally patched copy of that `IrDecl` for optimistic updates and for drag bases. All Studio services go through a small `FocusHost` trait (implemented for `StudioCtx`, faked in tests), because the pinned `Workspace`/`SpriteCache`/`Theme` bodies are still `todo!()` on main. Edits leave as `march_edit::EditOp`s.

**Tech Stack:** Rust 2024, egui 0.37, egui_kittest 0.37 (wgpu, dev only, screenshots), march-ir/march-gamepack/march-sema/march-preview; march-hoi4 only in tests.

**Spec:** `docs/superpowers/specs/2026-12-01-march-studio-part1-design.md` (§6, §8a, §10 "Layout rules may change for dragging"); parent plan `docs/superpowers/plans/2026-12-01-march-studio-part1.md` (Track 5).

## Global Constraints

- egui 0.37; no `hoi4` in `crates/march-studio-focus/src` (core studio crates are game-agnostic).
- Do not edit march-edit / march-studio-ui / march-studio-inspector; build against their pinned signatures.
- march-hoi4 changes limited to `layout.rs`/`focus.rs` and docs.
- Edits are `EditOp`s; values are MARCH source text. `SetClause` expr is the expression without the clause's outer parentheses; `SetAttribute{name:"layout", args}` args without `@layout( )`.
- Every crate: `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check` green.

## Review Focus

1. Dropping a dragged focus onto an occupied cell → only the dragged focus slides; nobody else moves (`offset_onto_taken_cell_slides_only_itself`).
2. A tree whose check failed or whose layout errors (E1312–E1314) → canvas shows the last good model plus a banner, never panics (`model_keeps_last_good_on_layout_error`).
3. Generated focuses (class/comptime) → read-only: no drag, no edit ops, link to source (`generated_focus_is_read_only`).
4. Removing the last prerequisite → `requires` clause removed, not `requires ()` (`remove_last_prerequisite_removes_clause`).
5. 500-focus trees → only visible boxes painted, layout+paint under 8 ms (`canvas_500_focuses_frame_budget`, release).

---

### Task 1: `@layout(dx:, dy:)` and pin-independent shift

**Files:** Modify `crates/march-ir/src/ir.rs` (`LayoutHint::Offset { dx: i32, dy: i32 }`, additive), `crates/march-sema/src/decl.rs` (`layout()` accepts `dx`/`dy`, each optional, default 0, not combinable with other forms), `crates/march-hoi4/src/layout.rs`, `crates/march-lsp/src/pack.rs` (attribute signature text), docs (contract 1 §4, contract 2 §7, guide language tour, CHANGELOG). Tests: `crates/march-hoi4/tests/focus.rs`, `crates/march-sema/tests/decls.rs`.

Rules:
- Placement pass as today, with `Offset` treated like no hint ("base" position). Auto columns of roots are shifted by `s` before placement.
- `s = -min x` of a placement run that ignores `At` pins and offsets (so neither pins nor offsets change it). Pin-free trees lay out exactly as before.
- After placement, offset focuses in source order: `final = base + (dx, dy)`; if closer than two units to any other focus on its row (non-offset focuses, earlier offset focuses' finals), slide one unit at a time (left if `dx < 0`, else right). Nothing else moves; auto children and `below/rightOf/leftOf` dependants use the base position.

- [ ] Tests (fail first): `offset_moves_only_that_focus` (A, B requires A, C requires A; C `Offset{dx:3,dy:1}` → C = auto C + (3,1); A, B identical to the hint-free layout), `offset_onto_taken_cell_slides_only_itself`, `adding_a_pin_does_not_shift_others` (layout with/without `At` on one leaf: other focuses equal), `offset_left_of_zero_does_not_shift_others`, `no_overlap_many` extended with random offsets; sema `layout_offset_form` (`@layout(dx: -2, dy: 1)` → `Offset{dx:-2,dy:1}`; `@layout(dx: 1, x: 2)` → E0608).
- [ ] Implement; update `layout_hints_example` expectation (pin no longer disables the shift: Root moves from x=1 to x=0).
- [ ] Docs + CHANGELOG note: generated x/y of trees with `@layout(x:, y:)` pins may shift once.
- [ ] `cargo test -p march-hoi4 -p march-sema -p march-lsp`; commit `feat(layout): @layout(dx:, dy:) offsets; leftmost shift independent of pins`.

### Task 2: Tree model (headless)

**Files:** Create `crates/march-studio-focus/src/model.rs`, `src/refexpr.rs`; Cargo deps march-ir, march-gamepack, march-sema, march-preview, march-diagnostics.

**Produces:**
- `TreeModel::build(tree: &DeclPath, out: &CheckOutput, decls: &[DeclInfo], pack: &dyn GamePack) -> Result<TreeModel, String>`; `TreeModel::relayout(&mut self, pack) -> Result<(), Vec<Diagnostic>>` (re-runs `pack.preview` on `self.ir`).
- `TreeModel { tree: DeclPath, file: PathBuf, ir: IrDecl, loc: Vec<IrLoc>, nodes: Vec<FocusBox>, edges: Vec<Edge>, errors: Vec<String> }`; `FocusBox { id, name, label, icon: Option<String>, days, x, y, decl: Option<DeclPath>, read_only: bool, source: Option<PathBuf> }`; `Edge { from, to: usize, kind: EdgeKind }` (march-preview `EdgeKind`).
- `refexpr::{to_source(&RefExpr, &dyn Fn(&str)->String) -> String, add(Option<&RefExpr>, id, or: bool) -> RefExpr, remove(&RefExpr, id) -> Option<RefExpr>}`.
- `TreeModel::base_positions(&self, pack, moving: &[usize]) -> Vec<(i32,i32)>` (positions with the moving focuses' hints cleared).

- [ ] Tests: `positions_equal_hook_output` (every focus tree in examples/valid checked with the HOI4 pack: model x/y == `x`/`y` in the `focusTree` hook's output), `generated_focus_is_read_only` (class_branch.march), refexpr round trips (`A && (B || C)`), `model_keeps_last_good_on_layout_error`.
- [ ] Implement; commit.

### Task 3: Edit operations

**Files:** Create `crates/march-studio-focus/src/edits.rs`.

**Produces:** pure functions on `&TreeModel` returning `Vec<EditOp>` and patching `model.ir` optimistically:
`move_to(model, pack, moves: &[(usize,(i32,i32))]) -> Vec<EditOp>` (offset; `(0,0)` removes the attribute), `anchor(model, i, kind: Anchor, target) -> EditOp`, `pin_here(model, i) -> EditOp`, `add_prerequisite(model, child, parent, or: bool) -> EditOp`, `remove_prerequisite(model, child, parent) -> EditOp`, `set_exclusive(model, a, b) -> EditOp`, `remove_exclusive(model, a, b) -> Vec<EditOp>`, `new_focus(model, pack, name, cell) -> Result<EditOp,String>`, `delete_focus(model, i) -> Vec<EditOp>` (RemoveDecl plus references in other focuses' `requires`/`excludes`/anchors), `delete_warning(model, i) -> String` (W1130 text).

- [ ] Tests: `drag_writes_offset_and_others_do_not_move` (drag a focus of focus_tree_basic: one `SetAttribute layout "dx: …, dy: …"`; after applying the hint to the IR and relaying out, only that focus moved, it is at the drop cell), `drag_back_removes_offset`, `add_prerequisite_and`, `add_prerequisite_or_joins_group`, `remove_last_prerequisite_removes_clause`, `exclusive_pair_ops`, `new_focus_lands_on_clicked_cell`, `delete_removes_references`, `read_only_focus_produces_no_ops`.
- [ ] Implement; commit.

### Task 4: Canvas view, painting and interaction

**Files:** Create `src/style.rs` (`CanvasStyle::for_theme(ThemeKind)`: Wartime / Slate palettes from mockup `theme-options.html`), `src/camera.rs` (eased pan/zoom, world↔screen), `src/canvas.rs` (paint + input → `Vec<CanvasAction>`), `src/host.rs` (`FocusHost` trait + impl for `StudioCtx`), `src/lib.rs` (`FocusTreeView::ui`).

Interactions: wheel zoom at cursor (eased), middle/right drag or Space+drag pan, `F` frame all; click select (→ `Selection::Decl`), Ctrl/Shift toggle, drag on empty = box select; drag selected focuses (ghost + grid snap, neighbour-slot chips "below X"/"right of X"/"left of X", drop writes offset, chip click writes anchor); drag from bottom-edge handle to another focus = prerequisite (Ctrl/⌘ = OR); context menu: Pin here, Remove offset/anchor, Make mutually exclusive (2 selected), Remove exclusive, Remove prerequisite, Delete (confirm dialog with W1130 text), Go to source (read-only); double-click empty → name prompt → new focus; Delete key → delete confirm. Read-only focuses: hatched badge, no drag.

- [ ] Tests (egui_kittest, no GPU): `click_selects_decl`, `box_select_selects_inside`, `drag_emits_offset_op`, `canvas_500_focuses_frame_budget` (`#[ignore]`, run `--release`).
- [ ] Screenshot test `#[ignore] studio_screens` (wgpu) → `target/studio-screens/focus_tree_basic_{wartime,slate}.png`; look at them, fix.
- [ ] Commit.

### Task 5: Finish

- [ ] `git merge main`, `cargo test --workspace`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`; commit.
