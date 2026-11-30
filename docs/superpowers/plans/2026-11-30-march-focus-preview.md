# Focus Tree Preview Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Render a focus tree to a self-contained HTML page (inline SVG, plain JS pan/zoom) without launching the game, with positions identical to the generated script.

**Architecture:** A game-agnostic crate `march-preview` holds the model (`TreePreview`, `PreviewNode`, `PreviewEdge`) and the HTML renderer. `march-gamepack` gains a default-`None` `GamePack::preview` method plus a generic `previews` walker. `march-hoi4` implements it for `focusTree` by sharing the exact focus/layout extraction the `focusTree` hook uses. `march preview` in the CLI opens the session and asks a seam (`tools::checked_program`) for typed IR; until the checker lands the seam returns `None` and the command says so.

**Tech Stack:** Rust 2024, no new third-party dependencies (insta for the snapshot test, already in the workspace).

**Spec:** `docs/superpowers/specs/2026-11-30-march-design.md` §10 ("Focus tree preview"); contracts 02 §6–§7, 04 §1/§4.

## Global Constraints

- `crates/march-preview/src/**` must not contain `hoi4` (any case) — `core_is_game_agnostic.rs`.
- Dependency direction: `march-gamepack → march-preview` (march-preview depends on nothing in the workspace). No cycles.
- `focusTree` hook output must stay byte-identical; all existing `march-hoi4` tests stay green.
- Output is deterministic (no hash-map iteration order, no time stamps).
- HTML is self-contained: no external URLs, fonts, scripts or images.
- Edit only: `crates/march-preview/**` (new), `crates/march-hoi4/**` (additive), `crates/march-gamepack/**` (additive), `crates/march-cli/**` (one subcommand), root `Cargo.toml`, contracts 02/04, this plan.
- Gates: `cargo test --workspace`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Review Focus

- Label `</text><script>alert(1)</script>` / `a & "b" 'c'` → appears escaped in text and in tooltips, never as markup (Task 1 test `escapes_user_text`).
- Non-ASCII labels (`Liège`, `日本`) pass through unchanged, page declares UTF-8 (Task 1 test `escapes_user_text`).
- Edge naming a focus that is not a node (prerequisite in another tree) → silently skipped, no panic (Task 1 test `dangling_edges_are_skipped`, Task 2 test `refs_outside_tree_are_ignored`).
- `excludes` written on both focuses → one red edge per pair, not two (Task 2 test `exclusive_pairs_once`).
- Layout error (`@layout` to a missing focus) → the same E1312 diagnostics as the hook, not a broken page (Task 2 test `preview_reports_layout_errors`).

---

### Task 1: `march-preview` crate — model and HTML renderer

**Files:** Create `crates/march-preview/{Cargo.toml,src/lib.rs,src/html.rs,tests/render.rs}`; modify root `Cargo.toml` (workspace dep `march-preview`).

**Interfaces — produces:**
- `TreePreview { title: String, nodes: Vec<PreviewNode>, edges: Vec<PreviewEdge> }`
- `PreviewNode { id: String, label: String, x: i32, y: i32, icon: Option<String>, cost_days: i64, tooltip: String }` — `x`/`y` in game grid units.
- `PreviewEdge { from: String, to: String, kind: EdgeKind }`; `enum EdgeKind { Prerequisite { group: usize }, Exclusive }` — prerequisite edges go prerequisite → dependant; `group` indexes the dependant's prerequisite groups (all edges sharing `(to, group)` are alternatives: an OR group when more than one).
- `pub fn render_html(trees: &[TreePreview]) -> String` — one page; a `<select>` switches trees when there is more than one.
- Constants (pub): `UNIT_X = 96`, `UNIT_Y = 130` px per game unit (the game's focus grid spacing); boxes `BOX_W = 168`, `BOX_H = 84`.

Rendering: one `<svg class="tree">` per tree with `viewBox` covering all boxes + margin. Box centre = `(x*UNIT_X, y*UNIT_Y)` shifted by the minimum. Each node `<g class="focus">` with `<title>` (tooltip: label, id, cost, icon, tooltip text), `<rect>`, label wrapped to ≤3 lines of ≤22 chars (`<tspan>`, ellipsis beyond), `"<n> days"`. Prerequisite: elbow `<path class="prereq">` (bottom of `from` → top of `to`), class `or` (dashed) for OR groups. Exclusive: `<line class="excl">` between box sides + red `⊘`-style marker at the midpoint. Colours as CSS variables with a `prefers-color-scheme: dark` override. JS: wheel zoom around cursor, drag pan, double-click / `0` resets — all by rewriting `viewBox`.

- [x] Tests (`tests/render.rs`): `snapshot_small_tree` (insta snapshot of 3 nodes, one AND, one OR pair, one exclusive), `escapes_user_text` (`<script>` label absent raw, `&lt;script&gt;` present; `&amp;`, `&quot;`; `Liège`, `日本` present; `<meta charset="utf-8">`), `and_prerequisite_is_solid`, `or_group_is_dashed` (two edges same `(to, group)` → class `prereq or`), `exclusive_is_red_marker` (`class="excl"` line + marker), `dangling_edges_are_skipped`, `deterministic` (render twice equal), `no_external_resources` (no `http://`, `https://`, `src=`), `several_trees_get_a_selector`.
- [x] Run: `cargo test -p march-preview` → fail (crate missing), implement, pass.
- [x] Commit.

### Task 2: Shared focus extraction + `GamePack::preview` for focus trees

**Files:** Modify `crates/march-gamepack/{Cargo.toml,src/lib.rs}`, `crates/march-hoi4/{Cargo.toml,src/focus.rs,src/lib.rs}`; create `crates/march-hoi4/src/preview.rs`, `crates/march-hoi4/tests/preview.rs`.

**Interfaces — produces:**
- `march_gamepack::GamePack::preview(&self, decl: &IrDecl, loc: &[IrLoc]) -> Option<Result<TreePreview, Vec<Diagnostic>>>` — default `None` (construct has no preview).
- `march_gamepack::previews(pack: &dyn GamePack, decls: &[IrDecl], loc: &[IrLoc]) -> Result<Vec<TreePreview>, Vec<Diagnostic>>` — every decl (recursing into children of decls without a preview) the pack previews, in source order; all diagnostics collected.
- `march_hoi4::preview::focus_tree_preview(tree: &IrDecl, loc: &[IrLoc]) -> Result<TreePreview, Vec<Diagnostic>>`; `Hoi4Pack::preview` returns it for `construct == "focusTree"`.
- In `focus.rs` (crate-private, used by hook and preview): `struct TreeFocuses<'a> { focuses: Vec<&'a IrDecl>, positions: Vec<(i32,i32)>, exclusive: Vec<Vec<String>> }`, `fn tree_focuses(tree: &IrDecl) -> Result<TreeFocuses, Vec<Diagnostic>>`, `fn prerequisite_groups(f: &IrDecl) -> Vec<Vec<String>>` (the CNF), `fn field_text(loc: &[IrLoc], decl, field) -> Option<IrLoc>` (was `&LoweringInput`).

Node: `id` = generated ID, `label` = `<id>.name` loc text else constant `name` else id, `icon` = `GFX_…` as written to script, `cost_days` = `time` (default 70), `tooltip` = desc text (may be empty). Title = tree generated ID after the last `__`. Exclusive edges: one per unordered pair, `from` = earlier focus.

- [x] Tests (`tests/preview.rs`): `positions_match_lowered_script` (lower the same tree with the hook, parse `x =`/`y =` per focus id from the script, compare to preview nodes), `positions_match_with_layout_override` (tree with `@layout(At)`, `Below`, `RightOf`), `labels_from_loc_then_field`, `edges_and_or_exclusive` (CNF groups → `Prerequisite{group}`), `exclusive_pairs_once`, `refs_outside_tree_are_ignored`, `preview_reports_layout_errors` (E1312), `pack_previews_only_focus_trees` (`Hoi4Pack::bundled().preview` on an `event` decl → `None`), `previews_walks_decls`.
- [x] Run `cargo test -p march-hoi4` → fail, refactor + implement, all (old + new) pass.
- [x] Commit.

### Task 3: `march preview` + docs

**Files:** Modify `crates/march-cli/{Cargo.toml,src/main.rs,src/tools.rs,tests/cli.rs}`, `docs/contracts/02-game-pack.md` (§6 trait listing + §7 preview), `docs/contracts/04-core-interfaces.md` (crate table + graph).

**Interfaces — consumes:** `march_gamepack::previews`, `march_preview::render_html`.
- `tools::checked_program(session: &Session) -> Option<CheckedProgram>` with `pub struct CheckedProgram { decls: Vec<IrDecl>, loc: Vec<IrLoc> }`; returns `None` until the checker exposes typed IR.
- `Cmd::Preview { build: BuildArgs, out: Option<PathBuf> }`: open session; `None` → `error: \`march preview\` needs the type checker (coming)`, exit 1; else previews → render → write `--out` or `<project>/target/preview.html`, print `Preview → <path>`. No previewable decl → error "no focus tree to preview".

- [x] Test `preview_needs_checker` in `tests/cli.rs` (new project, `march preview` fails, stderr contains `needs the type checker`).
- [x] Implement, docs, commit.
- [x] Gates: `cargo test --workspace`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.
