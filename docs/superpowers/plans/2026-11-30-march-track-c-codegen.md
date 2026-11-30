# MARCH Track C — Code Generation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A `march-codegen` crate that turns typed IR (track B's output) into the mod's output files: Paradox script per output path, scripted effects/triggers, localisation per language, and a source map.

**Architecture:** Three stages inside one crate. (1) *Function planning*: count effective call sites of generated functions, decide inline / scripted / dropped (spec §5.4), and inline at IR level (so game pack hooks only ever see `CallScripted` for functions that really are scripted). (2) *Lowering*: `IrEffect`/`IrTrigger` → span-carrying nodes → `PdxNode`, using only `GamePack::variables()` and `GamePack::compare_ops()` for game-specific spelling; exposed publicly so pack hooks can lower blocks the same way. (3) *Assembly*: call the pack's `LoweringHook` per top-level `IrDecl`, take pre-lowered comptime output and top-level raw blocks, concatenate per path in source order, write with `march_pdx::write_script`/`write_loc`, and record source map lines.

**Tech Stack:** Rust 2024, existing workspace crates (`march-ir`, `march-pdx`, `march-gamepack`, `march-project`, `march-diagnostics`); `march-hoi4` as dev-dependency only.

**Spec:** `docs/superpowers/specs/2026-11-30-march-design.md` (§5.4, §8.3) and contracts 01 (§6, §11), 02 (§4.3, §6), 03 (§6, §7), 04.

## Global Constraints

- `crates/march-codegen/src/` must not contain the string `hoi4` (any case); enforced by `crates/march-cli/tests/core_is_game_agnostic.rs`.
- Never hard-code variable effect/trigger names: use `GamePack::variables()`.
- Comparisons go through `march_pdx::lower_compare(op, pack.compare_ops())`; a `true` wrap flag means `NOT = { … }`.
- Localisation: `write_loc` (UTF-8 BOM, `l_<lang>:`, ` key:0 "text"`), path from `GamePack::output_path(&OutputKind::Localisation { language }, mod_id)`.
- Source map: `out_file` relative to mod folder, `src_file` relative to project root (forward slashes), `out_line` 1-based, `src_*` byte offsets.
- Diagnostic codes for codegen: `E12xx`, registered in `docs/contracts/04-core-interfaces.md` in the same change.
- Do not change existing public signatures in other crates; additive helpers only.

## Review Focus

1. Raw `paradox { }` text written with its source indentation (spaces or tabs) → re-indented to the output depth, blank lines without trailing tabs (Task 2: `raw_is_dedented_and_reindented`).
2. `!(x >= 30%)` / `NOT` over several triggers → Paradox `NOT = { a b }` means NOR, so multi-node bodies must be wrapped in `AND` (Task 2: `not_of_and_wraps_in_and`).
3. The same loc key produced twice with different text (e.g. two hooks) → error, not silent overwrite; identical duplicates collapse (Task 4: `duplicate_loc_key`).
4. A hook or `@file` path that is absolute, uses `\` or `..` → rejected so nothing is written outside the mod folder (Task 4: `bad_output_path_is_rejected`).
5. A function used once inside another function that is itself inlined in many places → its effective use count multiplies (Task 3: `effective_call_sites_multiply_through_inlined_callers`).

## File Structure

```
crates/march-pdx/src/lib.rs          + pub fn line_count(&PdxNode) -> usize; raw blank lines unindented
crates/march-codegen/Cargo.toml
crates/march-codegen/src/lib.rs      crate docs, public types (CodegenInput, Item, CodegenOutput, GeneratedFile), generate()
crates/march-codegen/src/lower.rs    LowerCtx, lower_effects/lower_trigger(s), spanned node tree, dedent
crates/march-codegen/src/functions.rs FnDef/FnBody/EmitHint/Emission, plan + IR inlining
crates/march-codegen/src/assemble.rs output paths, files, source map, localisation
crates/march-codegen/tests/common/mod.rs  TestPack (neutral game, own hook)
crates/march-codegen/tests/{lower,functions,generate,realistic}.rs
docs/contracts/04-core-interfaces.md E12xx codes
```

---

### Task 1: march-pdx `line_count` + raw blank lines

**Files:** Modify `crates/march-pdx/src/lib.rs`; Test `crates/march-pdx/tests/writer.rs`

**Interfaces:** Produces `march_pdx::line_count(node: &PdxNode) -> usize` = number of lines `write_script(&[node.clone()])` produces.

- [ ] Test `line_count_matches_writer`: for a nested block, an empty block, a raw node with 3 lines, assert `line_count(n) == write_script(&[n]).lines().count()`.
- [ ] Test `raw_blank_lines_have_no_indent`: raw `"a\n\nb"` inside a block writes `"\ta\n\n\tb\n"` for those lines.
- [ ] Implement; run `cargo test -p march-pdx`; commit.

### Task 2: Lowering IR → Paradox

**Files:** Create `crates/march-codegen/{Cargo.toml,src/lib.rs,src/lower.rs}`, `tests/common/mod.rs`, `tests/lower.rs`.

**Interfaces (produces):**
- `pub struct LowerCtx<'a> { pub variables: &'a VariableSyntax, pub compare_ops: &'a [PdxOp] }`, `LowerCtx::from_pack(&'a dyn GamePack)`.
- `pub fn lower_effects(effects: &[IrEffect], ctx: &LowerCtx) -> Vec<PdxNode>`
- `pub fn lower_trigger(t: &IrTrigger, ctx: &LowerCtx) -> Vec<PdxNode>` (implicit-AND list: `And` flattens)
- `pub fn lower_arg(a: &IrArg, ctx) -> PdxValue`, `pub fn scope_key(&IrScopeRef, ctx) -> Vec<String>`, `pub fn negate_arg(&IrArg) -> Option<IrArg>`
- crate-internal `SNode { key, op, value: SValue, span: Option<Span> }`, `SValue::{Leaf(PdxValue), Block(Vec<SNode>)}`, `SNode::to_pdx()`; `lower_effects_spanned`, `lower_trigger_spanned` used by Task 4.

Rules: `Call` with one arg named `value` → `name = v`; no args → `name = yes`; else block. `If` → `if = { limit = { … } then }`, `els == [If]` → `else_if`, otherwise `else = { … }`. `Scoped` → nested blocks per path element (`This` → body inline; `Root/Prev/From` → `ROOT/PREV/FROM`; `Var(x)` → `<reference_prefix>x`). `Iterate` → `form = { limit = { filter } body }`. `SetVar`/`VarOp` → `<vars.set|add|sub|mul|div> = { name = value }`. `CompareVar` → `<vars.check> = { name <op> value }` with compare lowering. `IrArg::Var(x)` → `Ident(prefix + x)`. `Not` of a compare negates the operator; `Not(Not x)` → x; `Not` / `Or` children with >1 node get `AND = { }`. `Always(b)` → `always = yes|no`. `CallScripted` → `name = yes`. `Raw` → dedented `PdxNode::raw`.

- [ ] Tests (TestPack with `compare_ops = [Lt, Gt, Eq]`, variables `set_var/add_var/…/check_var`, prefix `v:`): `ge_becomes_not_lt`, `le_and_ne_rewrite`, `supported_op_kept`, `not_of_compare_negates`, `not_of_and_wraps_in_and`, `or_children`, `variable_ops_use_pack_names`, `compare_var_uses_check`, `negative_add` (`add_x = -0.05`), `iterator_with_filter`, `else_if_chain` (3 branches + else), `scoped_paths_nest`, `raw_is_dedented_and_reindented`, `call_forms`.
- [ ] Implement; `cargo test -p march-codegen`; commit.

### Task 3: Function planning and IR inlining

**Files:** Create `src/functions.rs`, `tests/functions.rs`.

**Interfaces (produces):**
- `pub enum FnBody { Effect(Vec<IrEffect>), Trigger(IrTrigger) }`
- `pub enum EmitHint { Auto, Inline, Scripted }` (from `@inline` / `@scriptedEffect`)
- `pub struct FnDef { pub name: String, pub body: FnBody, pub hint: EmitHint, pub external_uses: u32, pub span: Span }`
- `pub enum Emission { Inline, Scripted, Dropped }`
- `pub const INLINE_MAX_SIZE: usize = 4` — IR node count (`fn ir_size`).
- crate-internal `pub(crate) struct FnPlan { decisions, inlined bodies }` with `plan(fns, roots_effects, roots_triggers) -> (FnPlan, Vec<Diagnostic>)`, `FnPlan::inline_effects(&[IrEffect]) -> Vec<IrEffect>`, `inline_trigger`, `inline_decl(&IrDecl) -> IrDecl`.

Decision per function (callers before callees, Kahn order over the call graph): `uses = root sites + Σ sites in reachable caller × (uses(caller) if caller inlined else 1) + external_uses`. `Inline` hint → Inline (Dropped if uses 0); `Scripted` hint → Scripted always; Auto: uses 0 → Dropped, uses 1 or size ≤ 4 → Inline, else Scripted; `external_uses > 0` forces Scripted for Auto. Cycle → E1201, members emitted Scripted. Effect `CallScripted` naming a trigger fn (or vice versa) → E1202, left as call.

- [ ] Tests: `unused_is_dropped`, `single_use_is_inlined`, `small_multi_use_is_inlined`, `large_multi_use_is_scripted`, `forced_inline`, `forced_scripted_even_unused`, `effective_call_sites_multiply_through_inlined_callers`, `inline_trigger_into_trigger`, `recursion_reports_e1201`.
- [ ] Implement; test; commit.

### Task 4: Assembly — `generate`

**Files:** Create `src/assemble.rs`; extend `src/lib.rs`; Test `tests/generate.rs`; Modify `docs/contracts/04-core-interfaces.md`.

**Interfaces (produces):**
```rust
pub struct CodegenInput {
    pub mod_id: String,
    pub files: BTreeMap<FileId, String>,     // FileId → project-relative path
    pub items: Vec<Item>,                    // source order
    pub functions: Vec<FnDef>,
    pub loc: Vec<IrLoc>,                     // extra entries not tied to an item
    pub default_language: String,            // "english"
    pub translations: Vec<Translation>,      // other languages (track F CSV import)
}
pub enum Item {
    Decl { decl: IrDecl, loc: Vec<IrLoc> },                        // lowered by the schema's hook
    Lowered { output: LoweringOutput, loc: Vec<IrLoc>, span: Span }, // comptime-fn lowering (track B)
    Raw { path: String, text: String, span: Span },                // top-level `@file` raw block
}
pub struct Translation { pub language: String, pub entries: BTreeMap<String, String> }
pub struct GeneratedFile { pub path: String, pub bytes: Vec<u8> }
pub struct CodegenOutput { pub files: Vec<GeneratedFile>, pub source_map: SourceMap,
                           pub functions: BTreeMap<String, Emission>, pub diagnostics: Vec<Diagnostic> }
pub fn generate(input: &CodegenInput, constructs: &ConstructRegistry, pack: &dyn GamePack) -> CodegenOutput
```

Behaviour: schema via `constructs.resolve(&[pack.id()], &decl.construct)`; unknown construct / hook missing / comptime schema given as `Decl` → E1203. Hook errors pass through. Hook gets the decl after IR inlining. Paths validated (E1204). Files sorted by path; per path, nodes in item order; scripted effects/triggers appended to their `output_path` files in `functions` order. Loc: item loc, then hook loc, then input loc; dedupe identical, conflicting text → E1205; translations follow default key order, missing keys fall back to default text. Source map: own lowered nodes map their IR span at the node's first line; hook/lowered top-level nodes map to the decl/item span; loc entry `i` → line `i + 2`; spans whose file is not in `files` are skipped.

- [ ] Tests (TestPack hook `"widget"` writes `widget = { id = <generated_id> }` to `widgets/<mod_id>.txt`): `multiple_decls_concatenated_in_order`, `scripted_functions_written_to_pack_paths`, `source_map_lines`, `loc_non_ascii_and_backslash` (`Liège "q" C:\x` and `日本`), `duplicate_loc_key`, `translations_fall_back`, `missing_hook_is_e1203`, `comptime_lowered_item`, `raw_item`, `bad_output_path_is_rejected`, `hook_sees_inlined_body`.
- [ ] Register E1201–E1205 in contract 4; test; commit.

### Task 5: Realistic case with the real pack + finish

**Files:** Test `crates/march-codegen/tests/realistic.rs`.

- [ ] Test `stability_ge_on_real_pack`: `Hoi4Pack::bundled()`, `Compare { stability, Ge, 0.3 }` → `NOT = {\n\tstability < 0.3\n}`; variable ops use `add_to_variable`; scripted effect path `common/scripted_effects/<mod>_effects.txt`, loc path `localisation/english/<mod>_l_english.yml`.
- [ ] `cargo test --workspace`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`; commit.
