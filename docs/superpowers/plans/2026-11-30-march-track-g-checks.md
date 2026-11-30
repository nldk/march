# Track G — Checks Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Lints over the checked IR, a mod conflict checker, an `error.log` translator and save-compatibility warnings, wired into `march check`, `march check --conflicts` and a new `march log`.

**Architecture:** New game-agnostic crate `crates/march-check` with one module per check. Everything game-specific (which construct is "fired", which folders hold which IDs, sprite folders, the error.log location) is data: `march_gamepack::checks::CheckRules`, returned by a new defaulted `GamePack::check_rules()`; the HOI4 pack loads it from `packs/hoi4/checks.toml`. `march-build` gets a seam (`CompileResult::program`) so lints and save checks run as soon as the compiler hands over the checked program; until then the conflict checker and log translator work on the last build output.

**Tech Stack:** Rust 2024, serde/serde_json/toml, `march_pdx::reader`, existing workspace crates. No new external dependencies.

**Spec:** `docs/superpowers/specs/2026-11-30-march-design.md` §8.2, §8.3, §9; contracts 2 §8, 3 §4/§6/§7, 4 §4.

## Global Constraints

- No `src/` file outside `march-hoi4` (and `march-cli/src/packs.rs`) mentions `hoi4` (`crates/march-cli/tests/core_is_game_agnostic.rs`).
- Codes: W1101–W1106 lints, W1110–W1114 conflicts, W1120 error.log, W1130 save compatibility, W0702 stale `march.ids.toml` entry (already registered). All warnings; registered in contract 4 §4 in the same change.
- `@allow(name)` names are camelCase: `neverFired` W1101, `neverAvailable` W1102, `neverSet` W1103, `neverChecked` W1104, `missingLoc` W1105, `missingIcon` W1106; the code (`W1101`) is accepted too.
- Reading third-party files never fails a command: unreadable/broken mod files → W1114 and the file is skipped; broken base-game files are skipped silently.
- Diagnostics without a source location use `march_check::UNLOCATED` (a `FileId` no `SourceDb` has; the renderer then shows message + help only).
- Changes outside `march-check`: additive only. Shared-crate additions: `march_gamepack::checks` + `GamePack::check_rules` (default `None`), `IdRegistry::entries`, `Hoi4Pack` loads `checks.toml`.
- `cargo test --workspace`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check` green.

## Review Focus

1. A mod's `descriptor.mod` (every mod has one) must not be reported as an overwritten file → `ignore_files` in rules; conflict test includes descriptors on both sides.
2. Our own installed copy in the game's mod folder (`<mod_id>.mod` → `mod/<mod_id>/`) must not be reported as a conflicting mod → `Session::conflicts` excludes it; CLI test installs a copy of the mod there.
3. Non-UTF-8 (Windows-1252) script files from other mods must not be skipped as broken → read lossily; conflict test writes a Latin-1 byte in a comment.
4. error.log lines repeat (the game logs the same error on every load) → translator deduplicates; test feeds a duplicated line.
5. An event that fires itself (option re-fires the event) is still never fired → mentions inside the event's own subtree do not count; lint test covers it.

---

### Task 1: Rules data and shared-crate additions

**Files:**
- Create: `crates/march-gamepack/src/checks.rs`; `packs/hoi4/checks.toml`
- Modify: `crates/march-gamepack/src/lib.rs` (module + `fn check_rules(&self) -> Option<&CheckRules> { None }`), `crates/march-hoi4/src/lib.rs` (field `checks`, loaded in `load`, returned by `check_rules`), `crates/march-project/src/ids.rs` (`pub fn entries(&self) -> impl Iterator<Item = (&str, u32)>`)
- Test: `crates/march-gamepack/src/checks.rs` (unit), `crates/march-hoi4/tests/checks.rs`

**Interfaces — Produces** (all `#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]`, `#[serde(deny_unknown_fields, default)]`):
```rust
pub struct CheckRules {
    pub unreferenced: Vec<UnreferencedRule>, // W1101
    pub prerequisites: Vec<PrerequisiteRule>, // W1102
    pub flag_kinds: Vec<String>,             // W1103/W1104: `{ ref = "Flag" }` param kinds
    pub visible_text: Vec<TextRule>,         // W1105
    pub icons: Vec<IconRule>,                // W1106
    pub sprites: Option<SpriteRule>,
    pub saved: Vec<String>,                  // constructs whose IDs saves keep (W1130)
    pub ids: Vec<IdRule>,                    // W1111
    pub loc_dir: Option<String>,             // W1112
    pub ignore_files: Vec<String>,           // never W1110 (descriptor.mod, thumbnail.png)
    pub error_log: Option<String>,           // relative to the parent of the user mod folder
}
pub struct FieldTest { pub field: String, pub is: FieldIs }  // enum FieldIs { True, False, NonZero, NonEmpty } (serde lowercase)
pub struct UnreferencedRule { pub construct: String, pub unless: Vec<FieldTest> }
pub struct PrerequisiteRule { pub construct: String, pub requires: String, pub excludes: Option<String> }
pub struct TextRule { pub construct: String, pub field: String, pub loc_key: String /* "{id}.title" */, pub unless: Vec<FieldTest> }
pub struct IconRule { pub construct: String, pub field: String, pub default: Option<String>, pub prefix: String, pub unless: Vec<FieldTest> }
pub struct SpriteRule { pub dirs: Vec<String>, pub extension: String, pub container: String }
pub struct IdRule { pub kind: String, pub dir: String, pub path: Vec<String> /* "*" any, "a|b" alternatives */, pub field: Option<String>, pub extension: String /* default "txt" */ }
impl CheckRules { pub fn from_toml(text: &str) -> Result<CheckRules, toml::de::Error> }
```
HOI4 values (`packs/hoi4/checks.toml`): unreferenced `event` unless `triggeredOnly` false / `meanTimeToHappen` nonzero; prerequisites `focus` requires `requires` excludes `excludes`; flag_kinds `["Flag"]`; visible_text event `title`/`desc` (`{id}.title`/`{id}.desc`, unless `hidden` true), focus `name` (`{id}`); icons focus `icon` default `goal_unknown`, event `picture` default `report_event_generic_read_write` unless hidden, prefix `GFX_`; sprites dirs `["interface"]`, extension `gfx`, container `spriteTypes`; saved `event`, `focusTree`, `focus`; ids: event (`events`, `country_event|news_event|state_event|unit_leader_event|operative_leader_event`, field `id`), focus (`common/national_focus`: `focus_tree/focus`, `shared_focus`, `joint_focus`, field `id`), focus tree (`focus_tree`, `id`), idea (`common/ideas`, `ideas/*/*`), decision (`common/decisions`, `*/*`), decision category (`common/decisions/categories`, `*`), scripted effect / scripted trigger (`*`); loc_dir `localisation`; ignore_files `descriptor.mod`, `thumbnail.png`; error_log `logs/error.log`.

- [ ] **Step 1:** Tests: `rules_parse_from_toml` (a small TOML with every table round-trips into the struct; unknown key is an error); `hoi4_pack_has_check_rules` (`Hoi4Pack::bundled().unwrap().check_rules()` is `Some`, has an `event` unreferenced rule and an `ids` rule for `events`); `entries_lists_ids` in `ids.rs`.
- [ ] **Step 2:** Run `cargo test -p march-gamepack -p march-hoi4 -p march-project` → FAIL (missing items).
- [ ] **Step 3:** Implement as above.
- [ ] **Step 4:** Tests pass.
- [ ] **Step 5:** Commit `feat(gamepack): check rules data; hoi4 pack provides checks.toml`.

### Task 2: `march-check` crate, program model and walker

**Files:** Create `crates/march-check/{Cargo.toml,src/lib.rs,src/program.rs}`; deps: march-diagnostics, march-ir, march-pdx, march-project, march-gamepack, march-codegen, serde, serde_json.

**Interfaces — Produces:**
```rust
pub const UNLOCATED: Span; // FileId(u32::MAX), 0..0
pub mod codes { pub const NEVER_FIRED: &str = "W1101"; … W1102..W1106, W1110..W1114, W1120, W1130, STALE_ID "W0702" }
pub struct Allow { pub span: Span, pub lints: Vec<String> }
/// What the checker (track B) hands over: the code generation input plus what codegen does not need.
pub struct Program { pub code: CodegenInput, pub allows: Vec<Allow>, pub externals: BTreeSet<String>, pub used_id_keys: BTreeSet<String> }
impl Program {
    pub fn decls(&self) -> Vec<&IrDecl>;            // every decl, children included, source order
    pub fn loc_entries(&self) -> Vec<&IrLoc>;       // code.loc + item loc + lowered output loc
    pub fn is_allowed(&self, lint: &str, code: &str, span: Span) -> bool; // span inside an Allow naming lint or code
}
pub(crate) struct Uses { reads: BTreeMap<String,(String,Vec<Span>)>, writes: … , mentioned_outside: BTreeSet<String>, raw_tokens: BTreeSet<String> }
pub(crate) fn collect_uses(program: &Program, pack: &PackData, flag_kinds: &[String]) -> Uses
```
`collect_uses` walks every decl (fields, clauses, blocks, children), every function body, `Item::Lowered` nodes and `Item::Raw` text. A string mentioned while the walker is inside decl `D` counts toward `mentioned_outside` only if it is not the ID of `D` or an ancestor. Flag uses: `IrEffect::Call`/`IrTrigger::Call` whose `CallDef` (pack effects / triggers by `game_name`) has a `ParamType::Ref(kind)` param with `kind` in `flag_kinds`; one-param calls take every arg, otherwise args keyed by the param name; effect = write, trigger = read. Variables (kind `variable`): `SetVar`/`VarOp` write; `CompareVar`, `IrArg::Var`, `IrScopeRef::Var` read. Raw text / lowered nodes: tokens split on characters outside `[A-Za-z0-9_.:@-]`.

- [ ] **Step 1:** Tests in `program.rs`: `decls_include_children`; `allow_matches_name_or_code_inside_span`; `mentions_inside_own_decl_do_not_count`; `flag_and_variable_uses_are_collected` (pack data with `set_flag`/`has_flag` Ref("Flag") calls).
- [ ] **Step 2:** FAIL. **Step 3:** implement. **Step 4:** PASS. **Step 5:** Commit `feat(check): crate, program model and IR walker`.

### Task 3: Lints

**Files:** Create `crates/march-check/src/lints.rs`, `src/sprites.rs`.

**Interfaces — Produces:**
```rust
pub struct LintContext<'a> { pub rules: &'a CheckRules, pub pack: &'a PackData, pub known_sprites: Option<&'a BTreeSet<String>> }
pub fn lint(program: &Program, ctx: &LintContext) -> Vec<Diagnostic>
pub fn sprites_in_gfx(nodes: &[PdxNode], container: &str) -> Vec<String> // `name` of every block inside top-level `container` blocks (case-insensitive key)
pub fn scan_sprites(root: &Path, rule: &SpriteRule) -> BTreeSet<String>     // tolerant; unreadable files skipped
```
Rules: W1101 decl of an `unreferenced` construct, no `unless` test true, ID not in `mentioned_outside`/raw tokens/externals. W1102 fixpoint over prerequisite graph: `Id(x)` true when `x` is unknown (extern) or available and not mutually exclusive with the focus (exclusion symmetric); `And` additionally false when two of its plain `Id` children exclude each other; message reason: cycle / mutually exclusive with prerequisite / requires an unavailable focus. W1103 read without write, W1104 write without read (skip externals and names in raw tokens), reported once per name at the first use, suppressed if any use is allowed. W1105 field const string empty/absent and no non-empty loc entry under `loc_key`. W1106 only when `known_sprites` is `Some`: `prefix + value` (unless already prefixed) missing. Every lint checks `is_allowed` with the decl (or use) span.

- [ ] **Step 1:** Tests (`crates/march-check/tests/lints.rs`, hand-built IR): `unfired_event_warns_fired_does_not`; `self_firing_event_is_exempt`; `event_firing_itself_still_warns`; `allow_silences_by_name_and_code`; `prerequisite_cycle_is_never_available`; `excluded_prerequisite_is_never_available`; `or_with_one_available_branch_is_fine`; `flag_checked_never_set_and_set_never_checked`; `variables_too`; `externals_and_raw_are_not_reported`; `missing_title_warns_hidden_does_not_loc_entry_counts`; `missing_icon_only_with_known_sprites`; `sprites_in_gfx_reads_names`.
- [ ] **Step 2:** FAIL. **Step 3:** implement. **Step 4:** PASS. **Step 5:** Commit `feat(check): lints W1101–W1106`.

### Task 4: Save compatibility

**Files:** Create `crates/march-check/src/saves.rs`.

**Interfaces — Produces:**
```rust
#[derive(Serialize, Deserialize, Default, PartialEq, Eq, Debug, Clone)]
pub struct SavedIds { pub ids: BTreeMap<String, BTreeSet<String>> } // kind → IDs; kinds: saved construct keywords, lowercased flag kinds, "variable"
impl SavedIds { pub fn collect(p: &Program, rules: &CheckRules, pack: &PackData) -> SavedIds; pub fn to_json(&self) -> String; pub fn from_json(t: &str) -> Result<SavedIds, serde_json::Error> }
pub fn ids_file_name(mod_id: &str) -> String // "<mod_id>.ids.json"
pub fn save_compat(previous: &SavedIds, current: &SavedIds, program: &Program) -> Vec<Diagnostic> // W1130
pub fn stale_ids(registry: &IdRegistry, used: &BTreeSet<String>) -> Vec<Diagnostic>             // W0702
```
Per kind: exactly one removed and one added decl ID → W1130 "`old` was renamed to `new`" at the new decl's span; otherwise each removed ID → W1130 unlocated. Help: `use @renamedFrom(<old name>) or @id("<old id>") to keep the old ID`. Externals are not collected.

- [ ] **Step 1:** Tests: `ids_json_round_trip`; `collect_ids_by_kind`; `removed_id_warns`; `single_rename_points_at_new_decl`; `unchanged_ids_are_quiet`; `stale_registry_entries_warn`.
- [ ] **Step 2–4:** FAIL → implement → PASS. **Step 5:** Commit `feat(check): save-compatibility warnings and stale ID entries`.

### Task 5: Mod conflict checker

**Files:** Create `crates/march-check/src/conflicts.rs`; test `crates/march-check/tests/conflicts.rs` (tempdirs; `tempfile` dev-dep).

**Interfaces — Produces:**
```rust
pub struct OtherMod { pub name: String, pub root: PathBuf, pub replace_paths: Vec<String> }
pub struct Descriptor { pub name: Option<String>, pub path: Option<String>, pub replace_paths: Vec<String> }
pub fn read_descriptor(text: &str) -> Descriptor
/// `*.mod` launcher files in the user mod folder; relative `path` resolves against its parent. Archives/missing folders skipped.
pub fn installed_mods(mod_dir: &Path) -> Vec<(PathBuf /*descriptor*/, OtherMod)>
pub fn read_mod_files(root: &Path) -> BTreeMap<String, Vec<u8>> // forward-slash relative paths
pub struct ConflictInput<'a> { pub files: &'a BTreeMap<String, Vec<u8>>, pub replace_paths: &'a [String], pub others: &'a [OtherMod], pub base_game: Option<&'a Path> }
pub fn check_conflicts(input: &ConflictInput, rules: &CheckRules) -> Vec<Diagnostic>
```
W1110 same path in our files and another mod (not `ignore_files`). W1111 same `(kind, id)` in our file and a *different* path of another mod or the base game (base-game files skipped when in a `replace_paths` dir or overridden by our same path). W1112 same `(language, key)` likewise, other mods' loc files filtered by `_l_<lang>.yml` names of our languages. W1113 another mod's `replace_path` equals a folder our files are in. W1114 another mod's file had reader errors (skipped). Rule dirs scanned non-recursively; loc dir recursively; text read lossily.

- [ ] **Step 1:** Tests: `same_file_path_warns_except_descriptor`; `duplicate_event_focus_idea_scripted_ids_warn`; `same_path_ids_are_not_reported_twice`; `duplicate_loc_key_same_language_only`; `base_game_ids_respect_replace_path_and_override`; `broken_third_party_file_warns_and_is_skipped`; `latin1_file_is_read`; `replace_path_over_our_folder_warns`; `installed_mods_reads_descriptors`.
- [ ] **Step 2–4:** FAIL → implement → PASS. **Step 5:** Commit `feat(check): mod conflict checker`.

### Task 6: error.log translator

**Files:** Create `crates/march-check/src/log.rs`.

**Interfaces — Produces:**
```rust
pub struct LogEntry { pub file: String, pub line: u32, pub message: String }
pub fn parse_log_line(line: &str) -> Option<LogEntry>
pub fn lookup<'m>(map: &'m SourceMap, out_file: &str, line: u32) -> Option<&'m SourceMapEntry> // nearest entry at or before
pub struct LogTarget<'a> { pub mod_files: &'a BTreeSet<String>, pub source_map: &'a SourceMap, pub file_ids: &'a BTreeMap<String, FileId> }
pub fn translate_log(log: &str, target: &LogTarget) -> Vec<Diagnostic> // W1120, deduplicated
```
Formats (leading `[…]` groups stripped): `Error: "<msg>" in file: "<path>" near line: <n>` (message = quoted text); `<path>:<n>: <msg>`; `<msg> in <path> line : <n>`. Paths: `\` → `/`; matched exactly or by `/<our path>` suffix. Mapped → span `Span(file_id, src_start, src_end)`; unmapped → `UNLOCATED`. Help: `the game reported this in <path> line <n>`.

- [ ] **Step 1:** Tests: `parses_in_file_near_line`; `parses_path_colon_line`; `parses_in_path_line_colon`; `other_lines_are_none`; `lookup_takes_nearest_before`; `translate_keeps_only_our_files_and_maps_spans`; `duplicates_are_reported_once`; `unmapped_line_is_unlocated`.
- [ ] **Step 2–4:** FAIL → implement → PASS. **Step 5:** Commit `feat(check): error.log translator`.

### Task 7: Build wiring

**Files:** Modify `crates/march-build/Cargo.toml` (+ march-check), `src/compiler.rs` (`pub program: Option<march_check::Program>` on `CompileResult`), `src/build.rs` (`pub struct CheckEnv { pub sprite_roots: Vec<PathBuf> }`, `build_checked(…, env: &CheckEnv)`; `build` = `build_checked` with default env), `src/session.rs` (`Session::build` passes game install + mod locations), create `src/checks.rs` (`Session::conflicts(mod_dir: Option<&Path>) -> Result<Vec<Diagnostic>, BuildError>`, `Session::translate_log(log: Option<&Path>) -> Result<Vec<Diagnostic>, BuildError>`, `Session::error_log_path`). Test: `crates/march-build/tests/checks.rs`.

With `program`: run `lint`, `stale_ids`, `save_compat` against `target/<variant>/<mod_id>.ids.json`; known sprites = sprites in generated files ∪ `sprite_roots` (only when a sprite rule exists and at least one root is given); in `Write` mode the new ids file is written next to the source map.

- [ ] **Step 1:** Tests (FakeCompiler returning a `Program`): `lints_run_when_the_compiler_returns_the_program`; `ids_json_written_and_removed_id_warns_next_build`; `check_mode_writes_no_ids_file`; `conflicts_against_mod_dir_excludes_own_install`; `translate_log_maps_through_the_source_map`.
- [ ] **Step 2–4:** FAIL → implement → PASS. **Step 5:** Commit `feat(build): run checks; conflicts and log translation per session`.

### Task 8: CLI, contract table, verification

**Files:** Modify `crates/march-cli/src/main.rs` (`Check { build, --conflicts, --mod-dir }`, new `Log { build, --log FILE }`), `crates/march-cli/Cargo.toml` (none expected), `crates/march-cli/tests/cli.rs`, `docs/contracts/04-core-interfaces.md` (codes + crate row/graph).

`march check --conflicts` checks the last build output (`target/<variant>/<mod_id>/`, error when missing: “run `march build` first”) instead of compiling; exit 0 with warnings. `march log` prints W1120 diagnostics and a count line; exit 1 only when the log or build output is missing.

- [ ] **Step 1:** Tests: `check_conflicts_reports_other_mods` (temp project, hand-written build output, `--mod-dir` with another mod + own installed copy, `--game-dir` empty folder); `check_conflicts_without_build_output_fails`; `log_translates_error_log_lines`.
- [ ] **Step 2–4:** FAIL → implement → PASS.
- [ ] **Step 5:** `cargo test --workspace && cargo clippy --all-targets -- -D warnings && cargo fmt --check` all green; commit `feat(cli): march check --conflicts and march log; contract 4 codes`.
