# Studio Track 6 — Event Editor + Visuals Seam Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `march-studio-event::EventView`: an in-game-like, click-to-edit event
window drawn from a pack-provided template, a picture picker, option
add/remove/reorder, per-option effect lists and a side panel (fires for, when,
firing mode, schema fields, "Fired by"); plus the generic `Visuals` capability
in march-gamepack implemented by march-hoi4.

**Architecture:** Three layers. (1) `march_gamepack::visuals` — plain data
(`EventWindowTemplate`, `FocusBoxHints`) and a `Visuals` trait reached through
`GamePack::visuals()` (default `None`); HOI4 fills it in `march-hoi4/src/visuals.rs`
from the 1.20 `eventwindow.gui` numbers. (2) Headless model in
`march-studio-event`: `model.rs` reads one event (and its options) out of the
document text with `march_syntax::parse`; `ops.rs` turns user intents into
`march_edit::EditOp`s; `fired_by.rs` lists references from
`CheckOutput.symbols`. All pure, all unit-tested. (3) egui view: `EventView::ui`
adapts `StudioCtx` to an `EventHost` trait (document text, check output, apply,
select, sprites, effect/condition lists) so the view is testable and
screenshot-able with a fake host while the other tracks' bodies are `todo!()`.

**Tech Stack:** Rust 2024, egui 0.37, egui_kittest 0.37 (wgpu, dev only) for
interaction tests and PNG screenshots, march-syntax/sema/driver/hoi4 (tests).

**Spec:** `docs/superpowers/specs/2026-12-01-march-studio-part1-design.md`
(§5.5, §7, §8a) and the Track 6 brief in
`docs/superpowers/plans/2026-12-01-march-studio-part1.md`.

## Global Constraints

- Core crates game-agnostic: no `hoi4` in `crates/march-studio-event/src` or
  `crates/march-gamepack/src` (tests may use march-hoi4).
- march-gamepack change is additive (new module + one defaulted trait method);
  documented in contract 2 §6. march-hoi4: only new `visuals.rs` + registration.
- Never copy game files into the repo; game art is read at runtime (SpriteCache
  in the app, a test-only DDS loader for screenshots).
- Don't edit march-edit / march-studio-ui / march-studio-inspector; use their
  pinned signatures (`Workspace::{document, apply, latest_check}`,
  `SpriteCache::texture`, `EffectList::ui`, `ConditionList::ui`).
- Edits are `EditOp`s only; offsets in `ReplaceText` are into the document
  text the model was read from.
- egui 0.37; both themes (Wartime, Slate) look right; clippy `-D warnings`, fmt.

## Decisions (pinned for this track)

| Intent | EditOp |
|---|---|
| title / desc text (string literal) | `SetField { decl: event, field, value: Some(quoted) }`; empty → `None` (schema default `""`) |
| title / desc that is not a plain literal | code edit: `SetField` with the typed expression text |
| picture | `SetField { field: picture, value: Some(ident) }` (value without `GFX_`) |
| option text | `ReplaceText` over the option's name literal (exact, keeps the rest) |
| add option | `AddDecl { file, parent: Some(event), text: "option \"New option\" {\n}" }` |
| remove option | `RemoveDecl { decl: event/option }` |
| move option up/down | one `ReplaceText` swapping the two adjacent option entries' source |
| bool / number / days field | `SetField`; value equal to the schema default → `None` |
| fires for | `ReplaceText` of the `for …` clause span (insert after the name when absent) |

`DeclPath` of an option: event segments + `("option", <option text>)`.
Quoting: `"` `\` newline tab escaped; `${…}` kept as interpolation.

## Review Focus

1. Event whose title is a constant / interpolated string → shown as code, never
   overwritten with a lossy literal (`non_literal_title_edits_as_code`).
2. File with a syntax error in another declaration → model still reads the event
   (parser recovery), view never panics (`model_survives_broken_neighbour`).
3. Option names containing quotes/`$`/unicode → escaping round-trips through the
   parser (`option_text_with_quotes_round_trips`).
4. No game install / no check yet → styled fallback window, side panel shows
   "checking…" instead of fired-by, nothing panics (`renders_without_game_or_check`).
5. Event declared with no options / no body → add option still works
   (`add_option_to_event_without_body`).

---

### Task 1: Visuals capability (march-gamepack) + HOI4 implementation

**Files:** Create `crates/march-gamepack/src/visuals.rs`, `crates/march-hoi4/src/visuals.rs`;
modify `crates/march-gamepack/src/lib.rs` (mod + `fn visuals(&self) -> Option<&dyn Visuals> { None }`),
`crates/march-hoi4/src/lib.rs` (mod + override), `docs/contracts/02-game-pack.md` §6.

**Interfaces (produced):**
```rust
pub struct Rect { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }
pub enum FontRole { Body, Heading, Typewriter }
pub enum TextAlign { Left, Center }
pub struct TextStyle { pub size: f32, pub color: [u8; 4], pub font: FontRole, pub align: TextAlign }
pub struct SpritePiece { pub sprite: String, pub rect: Rect }       // frame art, window coords
pub struct EventWindowTemplate {
    pub construct: String, pub title_field: String, pub desc_field: String,
    pub picture_field: String, pub option_child: String,
    pub triggered_field: Option<String>, pub mtth_field: Option<String>,
    pub size: (f32, f32), pub title: Rect, pub title_style: TextStyle,
    pub desc: Rect /* top-left + width; height grows */, pub desc_style: TextStyle,
    pub picture: Rect, pub options: Rect /* first slot */, pub option_step: f32,
    pub option_style: TextStyle, pub option_sprite: Option<String>,
    pub frame: Vec<SpritePiece>, pub paper: [u8; 4], pub ink: [u8; 4], pub border: [u8; 4],
    pub option_fill: [u8; 4],
}
pub struct FocusBoxHints { pub spacing: (f32, f32), pub item_size: (f32, f32), pub icon_size: (f32, f32) }
pub trait Visuals: Send + Sync {
    fn event_window(&self) -> Option<&EventWindowTemplate> { None }
    fn focus_box(&self) -> Option<&FocusBoxHints> { None }
    fn sprite_name(&self, construct: &str, field: &str, value: &str) -> String { value.into() }
    fn sprite_catalog(&self, construct: &str, field: &str, install: Option<&Path>) -> Vec<String> { vec![] }
}
```
HOI4 values (1.20 `interface/eventwindow.gui`): window 581×427, title at
(14,70) 551×32 typewriter 22 centred, desc at (31,121) width 512 typewriter 16,
picture (5,226) 210×176, options first slot (215,220) 300×47 step 47
(`GFX_event_option_entry`), frame pieces `GFX_event_report_top_win` (0,0,581,121),
`GFX_event_report_tileable_midsection` (0,121,580,100), `GFX_event_report_bottom_win`
(0,221,581,206). Focus: spacing 96×130, item 165×128, icon 100×88.
`sprite_name("event","picture",v)` → `GFX_` + v unless it starts with `GFX_`;
`("focus","icon",v)` likewise. `sprite_catalog("event","picture", Some(dir))`
scans `dir/interface/*.gfx` for spriteTypes whose texture is under
`gfx/event_pictures/`, returns names without `GFX_`, sorted, deduped.

- [ ] Tests (march-hoi4 `tests/visuals.rs`): `hoi4_event_template_is_sane`
  (all rects inside the window, title above desc above options, option slots fit,
  size == 581×427, fields exist in the bundled `event` construct schema),
  `hoi4_sprite_names_add_gfx_prefix`, `hoi4_picture_catalog_reads_gfx_files`
  (temp dir with two gfx files: one event picture, one non-event sprite),
  `default_pack_has_no_visuals` (gamepack unit test with a minimal fake).
- [ ] Implement, contract 2 §6 entry, commit.

### Task 2: Event model (headless)

**Files:** Create `crates/march-studio-event/src/model.rs`; deps march-syntax, march-diagnostics, march-gamepack, march-sema.

**Interfaces:**
```rust
pub enum TextValue { Literal(String), Code(String), Missing }
pub struct OptionModel { pub path: DeclPath, pub text: String, pub name_span: (u32, u32),
                         pub entry_span: (u32, u32), pub body: Option<String> }
pub struct EventModel { pub path: DeclPath, pub keyword: String, pub name: String,
    pub for_clause: Option<(String /*text*/, u32, u32)>, pub name_end: u32,
    pub fields: BTreeMap<String, (String /*expr source*/, TextValue)>,
    pub clauses: BTreeMap<String, String>, pub blocks: BTreeSet<String>,
    pub options: Vec<OptionModel> }
impl EventModel { pub fn read(text: &str, path: &DeclPath, option_child: &str) -> Option<EventModel>;
                  pub fn field_text(&self, name: &str) -> TextValue; }
pub fn quote(text: &str) -> String;
```
- [ ] Tests: reads example `event_conditions.march` (title literal, two options with
  texts and spans whose slices start with `option "`), `model_survives_broken_neighbour`,
  `non_literal_title_reads_as_code`, `quote` round-trip via parser
  (`option_text_with_quotes_round_trips`).

### Task 3: Edit ops

**Files:** Create `crates/march-studio-event/src/ops.rs`.
```rust
pub fn set_text(m: &EventModel, field: &str, text: &str) -> EditOp;
pub fn set_code(m: &EventModel, field: &str, code: &str) -> EditOp;
pub fn set_option_text(m: &EventModel, index: usize, text: &str) -> Option<EditOp>;
pub fn set_picture(m: &EventModel, field: &str, value: &str) -> EditOp;
pub fn add_option(m: &EventModel, keyword: &str) -> EditOp;
pub fn remove_option(m: &EventModel, index: usize) -> Option<EditOp>;
pub fn move_option(m: &EventModel, text: &str, index: usize, up: bool) -> Option<EditOp>;
pub fn set_value(m: &EventModel, field: &str, value: &str, default: Option<&str>) -> EditOp;
pub fn set_for(m: &EventModel, text: &str, scope: &str, target: &str) -> EditOp;
```
- [ ] Tests (exact EditOps): title edit, empty title → None, option text ReplaceText
  slice equals the old literal, picture, add (incl. `add_option_to_event_without_body`),
  remove, move up/down produce text that re-parses with swapped order and keeps a
  comment between options, move first-up/last-down → None, bool default → None.

### Task 4: Fired-by

**Files:** Create `crates/march-studio-event/src/fired_by.rs`.
```rust
pub struct FiredBy { pub label: String /* "focus X in tree T" */, pub decl: Option<DeclPath>, pub file: PathBuf, pub line: u32 }
pub fn fired_by(out: &CheckOutput, event: &DeclPath, texts: &dyn Fn(&Path) -> Option<String>) -> Vec<FiredBy>;
```
Finds the `DefKind::Declaration` def named like the event in a file whose path
ends with `event.file`; for each `references(def.span)` builds the chain of
enclosing declarations (defs whose `full_span` contains the use) → `DeclPath`.
- [ ] Test (`tests/fired_by.rs`, march-driver + march-hoi4 dev-deps): project with
  event A, event B whose option fires A, a focus tree whose focus fires A →
  two entries pointing at B/option and tree/focus; event with no uses → empty.

### Task 5: View + host + screenshots

**Files:** Create `src/host.rs` (`EventHost` trait + `impl for StudioCtx`),
`src/view.rs` (window painter, inline editors, picker, options list, side panel),
`src/style.rs` (palette per `ThemeKind`); modify `src/lib.rs`;
tests `tests/view.rs` (kittest + fake host), `tests/screens.rs` (wgpu, writes
`target/studio-screens/event_editor_{wartime,slate}.png`; skips if no adapter).
```rust
pub trait EventHost {
    fn source(&self, file: &Path) -> Option<String>;
    fn check(&self) -> Option<Arc<CheckOutput>>;
    fn apply(&mut self, op: EditOp);
    fn select(&mut self, decl: DeclPath);
    fn visuals(&self) -> Option<&dyn Visuals>;   // via pack
    fn install(&self) -> Option<PathBuf>;
    fn sprite(&mut self, ctx: &egui::Context, name: &str) -> Option<egui::TextureHandle>; // None = missing
    fn theme(&self) -> ThemeKind;
    fn effect_list(&mut self, ui: &mut egui::Ui, decl: &DeclPath, block: &str, source: &str);
    fn condition_list(&mut self, ui: &mut egui::Ui, decl: &DeclPath, clause: &str, source: &str);
}
impl EventView { pub fn ui_with(&mut self, ui: &mut egui::Ui, host: &mut dyn EventHost); }
```
- [ ] Tests: `clicking_title_and_typing_applies_set_field`, `option_buttons_emit_ops`
  (add/remove/up), `picking_picture_applies_set_field`, `renders_without_game_or_check`,
  `fired_by_click_selects`.
- [ ] Screenshot test on `examples/valid/event_conditions.march`, both themes; look at them.
- [ ] Final: merge main, workspace test/clippy/fmt.

## Notes from execution

- `EventWindowTemplate` also got `hidden_field` (hidden events show a banner).
- `fired_by` takes a `source(file)` closure: the checker's output has no
  source text, and option names are only in the text (`decl_at`).
- Phosphor code points are local constants (`src/icons.rs`): egui-phosphor
  0.14 depends on egui 0.36, so linking it pulls in a second egui.
- `import events.{Target}` of a `pub event` fails with E0201 ("module has no
  item"); `import events` + `events.Target` works. Noted for the language
  owner, not changed here.
