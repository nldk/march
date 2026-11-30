# Track D — HOI4 Game Pack Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A working HOI4 game pack: Paradox script reader, generated data layer from the game docs, game data (tags/states), complete overlay for the example corpus, `event`/`option`/`focusTree`/`focus` constructs, lowering hooks with focus layout, and descriptors.

**Architecture:** Game-agnostic reader in `march-pdx::reader`; everything HOI4-specific in `march-hoi4` (modules `manifest`, `docs`, `game`, `emit`, `event`, `focus`, `layout`, `descriptor`) and `packs/hoi4/`. Hooks lower `IrDecl` → `PdxNode` with a private IR→Paradox emitter (`emit`), since `LoweringHook` has no access to track C's code generator (contract gap, reported).

**Tech Stack:** Rust 2024, serde/toml/serde_json, insta not needed.

**Spec:** `docs/superpowers/specs/2026-11-30-march-design.md` §6–§7; contracts 1 (§8.4, §11, §12), 2 (normative), 3 (§4, §6), 4.

## Global Constraints

- Never copy Paradox files into the repo; doc-parser tests use hand-written fixture strings (spec §7.3).
- No `src/` file outside `march-hoi4` mentions `hoi4` (core_is_game_agnostic test).
- Diagnostics from this track use E13xx (registered in contract 4).
- Shared crates: only additive changes (march-pdx `reader` module; march-gamepack: `ParamType::Ref`, `ParamDef::march_name`, `PropertyDef::add_only`, `GamePack::comptime_lists` default method).
- HOI4 script operators: only `<`, `>`, `=`; others via `march_pdx::lower_compare`.
- Descriptor `path="..."` uses forward slashes and escapes `"`.
- `cargo test --workspace`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check` green at the end.

## Review Focus

- Messy third-party script (unbalanced braces, unterminated strings, BOM/CRLF, `@var`) must produce diagnostics, never panic — reader tests `unbalanced_*`, `unterminated_string`, fuzz-ish `never_panics_on_garbage`.
- Doc sections without fences, `### Example:` sub-headings, empty "Supported Scopes:" and TOC headings — doc parser tests.
- Two `@layout(x:, y:)` pins on the same cell → E1314; relative hints in a cycle → E1313; auto layout never overlaps — layout tests `no_overlap_*`.
- `requires (A || B) && C` and `(A && B) || C` → correct prerequisite CNF — focus test `prerequisites_cnf`.
- Install paths with spaces/backslashes/quotes in descriptors — descriptor test `path_escaping`.

---

### Task 1: Paradox script reader (`march-pdx/src/reader.rs`)

**Interfaces — Produces:**
- `pub fn read_script(text: &str, file: FileId) -> (Vec<PdxNode>, Vec<Diagnostic>)`
- `pub fn read_loc(text: &str, file: FileId) -> (Option<String>, Vec<(String, String)>, Vec<Diagnostic>)` (language, entries)
- Codes: E1301 unmatched `}`, E1302 unclosed `{`, E1303 unterminated string, E1304 operator without key or value.

Rules: BOM skipped, CRLF/CR are whitespace, `#` comments outside strings, quoted keys/values (`\"`, `\\` unescaped), ops `= < > <= >= != == ?=` (`==`/`?=` → `Eq`), bare items (`{ GER ENG }`), bare blocks, `@name = …` nodes dropped, words → `Int` / `Fixed` / `Ident` (dates and >3 decimals stay `Ident`), `key = rgb { … }` reads as `key = rgb` + bare block. Iterative (explicit stack), never panics.

- [ ] Tests (`crates/march-pdx/tests/reader.rs`): `key_values`, `nested_blocks`, `bare_list`, `comparison_ops`, `quoted_strings`, `bom_crlf_comments`, `at_vars_skipped`, `numbers_and_dates`, `unbalanced_close`, `unclosed_open`, `unterminated_string`, `missing_value`, `never_panics_on_garbage`, `roundtrip_with_writer`, `loc_file`.
- [ ] Implement; add `march-diagnostics` dep to march-pdx; commit.

### Task 2: Gamepack additive fields + pack manifest

**Interfaces — Produces:**
- `ParamType::Ref(String)` (`ty = { ref = "Event" }`), `ParamDef::march_name: Option<String>`, `PropertyDef::add_only: bool`, `GamePack::comptime_lists(&self) -> Vec<(String, String)>` (default empty).
- `march_hoi4::PackManifest { id, name, game_versions, steam_folder, effects_doc, triggers_doc, mod_dir: ModDirs { linux, windows, macos }, comptime_lists }` read from `pack.toml`; `Hoi4Pack::manifest()`; `default_mod_dir` and `detect_install` use it (single source of truth). `detect_install` also scans `steamapps/libraryfolders.vdf` `"path"` entries.
- [ ] Tests: gamepack `ref_param_and_march_name`, `add_only_property`; hoi4 `manifest_drives_mod_dir`, `library_folders_parsed`.
- [ ] Implement, document in contract 2 §4.2/§4.3/§6; commit.

### Task 3: Generated layer (`march-hoi4/src/docs.rs`)

**Interfaces — Produces:**
- `pub fn parse_docs(effects_md: &str, triggers_md: &str) -> PackData` — sections `## name` with a `* Supported Scopes:` line; scopes → PascalCase (`INDUSTRIAL_ORG` → `IndustrialOrg`), `any`/empty → `[]`; `[[scope]]` emitted per game scope; description = first fenced block or plain text; params `[{ name = "value", ty = "raw" }]`; first occurrence wins.
- `pub fn sync_generated(install: &Path, cache: &Path) -> Result<PathBuf, PackError>` → `<cache>/<version>/generated.toml`, regenerated only when missing; `pub fn default_cache_dir() -> Option<PathBuf>` (`<user cache>/march/packs/hoi4`).
- `Hoi4Pack::load(root, generated: Option<&Path>)` → `generated.overlay(overlay)`.
- [ ] Tests with inline fixtures: `parses_entries`, `skips_toc_headings`, `scopes_mapping`, `description_without_fence`, `sync_writes_versioned_cache`, `generated_merges_under_overlay`; `#[ignore]` real-install test.
- [ ] Implement; commit.

### Task 4: Game data (`march-hoi4/src/game.rs`)

- `load_game(Some(install))`: version; objects `Country` (tags from `common/country_tags/*.txt`, before `dynamic_tags = yes`; name from English loc `<TAG>`) and `State` (`history/states/*.txt`: id, name from loc `STATE_<id>`, props `owner`, `category`, `manpower`, `march_name` when the PascalCase name is unique and not a tag). Loc read from `localisation/english/**.yml` (`replace/` wins).
- `comptime_lists` from pack.toml: `states → State`, `countries → Country`.
- [ ] Tests with temp-dir fixtures: `reads_tags_and_states`, `dynamic_tags_skipped`, `pascal_names_unique_only`; `#[ignore]` real install (BEL, state 6).
- [ ] Implement; document list names and prop types in contract 2 §5; commit.

### Task 5: Overlay data

Add/fix: `add_political_power` fixed; `has_stability`; `has_war_support` + `warSupport` compare; `num_of_factories`/`num_of_civilian_factories`/`num_of_military_factories` → `factories`, `civilianFactories`, `militaryFactories` (Country compare); State `infrastructure`, `dockyards`, `civilianFactories` add-only; `country_event` as `fire(id: Event, delay: Days)`; `has_country_flag` as `hasFlag`, `set_country_flag`/`clr_country_flag` as `setFlag`/`clearFlag`; `add_ideas`/`has_idea` (ref Idea); link `controller`; iterators `controlledStates`, `neighbors` (`every_neighbor_country`/`any_neighbor_country`).
- [ ] Test `crates/march-hoi4/tests/overlay.rs::example_corpus_names_exist` lists every property/effect/trigger/link/iterator used in `examples/valid` and asserts each resolves with the expected kinds/types; fix gamepack `load.rs` for `has_stability`.
- [ ] Commit.

### Task 6: Constructs (`packs/hoi4/lib/*.march`)

`event.march` (`event` for scope, name id numeric, defines Event, fields title/desc/picture/hidden/triggeredOnly/fireOnlyOnce/meanTimeToHappen/news, clause when, blocks immediate/after, body decls, child option many, hook "event"; `option` name text, clause when, field aiChance, body effect, hook "option"); `focus.march` (`focusTree` for Country, name id prefixed, defines FocusTree, body decls, child focus many, hook "focusTree"; `focus` as contract 1 §8.4 plus desc/aiWeight, hook "focus").
- [ ] Test `lib_files_declare_constructs` (text-level: each keyword, hook names match `Hoi4Pack::hook`). Commit.

### Task 7: Emitter + event hook

- `emit::effects(&[IrEffect]) -> Vec<PdxNode>`, `emit::trigger(&IrTrigger) -> Vec<PdxNode>` (top-level And flattened; else-if chains → `else_if`; compare via `lower_compare`; vars via `VARIABLES`).
- `EventHook`: `add_namespace`, `country_event`/`state_event`/`unit_leader_event`/`news_event` (E1310 otherwise), title/desc/picture (`GFX_` prefix added), hidden, `is_triggered_only` iff triggeredOnly and no MTTH, `mean_time_to_happen = { days }`, `fire_only_once`, trigger = target check (`tag = BEL` / `state = 6`) + `when`, immediate/after, options (`name = <id>.option<n>`, `trigger`, `ai_chance`, body from `blocks["body"]`). Path `events/<mod_id>_events.txt`. `option`/`focus` hooks return empty output (lowered by their parent).
- [ ] Tests: `emit_*` per IR variant, `event_basic_lowering`, `event_conditions_lowering`, `hidden_mtth_event`, `state_event_target`, `bad_scope_e1310`. Commit.

### Task 8: Focus tree hook + layout

- `layout::layout(&[FocusNode]) -> Result<Vec<(i32,i32)>, Vec<Diagnostic>>`: y = longest prerequisite path; x tidy over primary-parent forest (leaf slots ×2, parents centred); hints applied in dependency order (subtree follows), `At` claims first (E1314 on clash), others shifted right by 2 until free; cycles E1313; unknown hint target E1312; normalise min x to 0 when no `At` pins.
- `FocusTreeHook`: `focus_tree = { id country = { factor = 0 modifier = { add = 10 tag = T } } default = no focus = {…} }`, E1311 when target isn't a tag; focus id/icon/x/y/cost (= days/7, Fixed if not whole)/prerequisite (CNF)/mutually_exclusive (symmetrised)/available/bypass/ai_will_do/completion_reward; loc `<id>` and `<id>_desc`. Path `common/national_focus/<mod_id>_<tree>.txt`.
- [ ] Tests: `layout_basic_tree`, `layout_hints_example`, `no_overlap_many`, `pin_clash_e1314`, `hint_cycle_e1313`, `prerequisites_cnf`, `exclusive_symmetric`, `focus_tree_lowering`. Commit.

### Task 9: Descriptor

`descriptor(manifest, mod_dir)` → `<mod_id>/descriptor.mod` (version, name, supported_version, tags `{ }` omitted, dependencies for `[mods]` with `load = "after"`) and `<mod_id>.mod` (same + `path="<mod_dir>"`). `mod_dir` = folder the game loads the content from.
- [ ] Tests `descriptor_files`, `path_escaping`, `dependencies`. Document in contract 2 §6; register E13xx in contract 4; final verification; commit.
