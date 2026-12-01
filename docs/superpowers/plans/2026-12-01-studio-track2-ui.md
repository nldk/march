# Studio Track 2 (`march-studio-ui`) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The shared look of MARCH Studio: Wartime and Slate themes, bundled fonts, Phosphor icons, polished widgets, a sprite cache that shows real game/mod icons, and toasts, plus a gallery and screenshot harness to judge the polish.

**Architecture:** Themes are data (`Palette` + `Metrics`) turned into an `egui::Style`; `Theme::apply` also stores the theme in the context so widgets read colours without extra parameters. Widgets are free functions / small builders in `widgets/`. `SpriteCache` indexes `spriteType`s from `.gfx` files (game install, then the mod's build output overriding), decodes DDS (own decoder: uncompressed with masks, DXT1/3/5, DX10 header for the same) and PNG/TGA (`image`), and keeps an LRU of textures; anything missing gets one shared placeholder texture.

**Tech Stack:** egui 0.37, egui-phosphor 0.14 (constants + font bytes only — it depends on egui 0.36, so fonts are registered by our own code), image 0.25, march-syntax lexer, march-pdx reader; dev: eframe 0.37 (example), egui_kittest 0.37 with `wgpu` (screenshots), ddsfile + march-assets (DDS fixtures), tempfile.

**Spec:** `docs/superpowers/specs/2026-12-01-march-studio-part1-design.md` (§8a) and the Track 2 brief in `docs/superpowers/plans/2026-12-01-march-studio-part1.md`.

## Global Constraints

- Pinned API from Task 0 kept exactly; additions reported.
- Fonts bundled under `crates/march-studio-ui/assets/fonts/` with `LICENSES.md`; all OFL 1.1: Inter 4.1 (Regular, SemiBold), JetBrains Mono 2.304 (Regular), Libre Baskerville (variable, Google Fonts repo).
- One icon font (Phosphor regular); no emoji in UI text.
- Game files are read at runtime only; never copied into the repo. Tests touching the real install are `#[ignore]`.
- Core crate is game-agnostic: no `hoi4` in `src/` (gfx/DDS are Paradox-generic).
- `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check` green.

## Review Focus

1. No game install and no build output → every sprite is the placeholder, no panic, `is_missing` true (`missing_sprite_uses_placeholder`).
2. Corrupt / truncated / unsupported DDS (e.g. BC7 via DX10) → `Err`, cache shows placeholder (`truncated_dds_is_an_error`, `unsupported_dx10_format_is_an_error`).
3. Half-typed code in a code box (unterminated string, stray `}`) → highlighting covers every byte, never panics (`classify_covers_every_byte_of_broken_code`).
4. Theme switch at runtime → the next frame uses the new palette everywhere (`apply_stores_theme_for_widgets`).
5. Text readability in both themes → contrast ratio of body text on panels ≥ 7:1, weak text ≥ 4.5:1 (`text_contrast_is_readable`).

---

### Task 1: Themes and fonts

**Files:** Create `src/theme.rs`, `src/fonts.rs`, `assets/fonts/*`; modify `src/lib.rs`, `Cargo.toml`. Test: unit tests in `src/theme.rs`.

**Interfaces — Produces:**
- `ThemeKind::{ALL, name(), from_name(&str) -> Option<ThemeKind>}`
- `#[derive(Clone)] pub struct Theme { pub kind, pub palette: Palette, pub metrics: Metrics }`; `Palette` fields: `bg_app, bg_panel, bg_surface, bg_raised, bg_input, border, border_strong, accent, accent_hover, accent_text, accent_soft, text, text_weak, text_faint, success, warning, error, info, selection, syn_keyword, syn_ident, syn_type, syn_function, syn_string, syn_number, syn_comment, syn_punct, syn_attribute`; `Metrics`: `radius_small, radius, radius_large: u8, border_width, spacing (xs/s/m/l), label_width, heading_serif: bool, letter_spaced_caps: bool`.
- `Theme::style(&self) -> egui::Style`, `Theme::apply(&self, ctx)` (sets dark/light style + stores `Arc<Theme>`), `Theme::current(ctx) -> Arc<Theme>` (Wartime if none), `Theme::heading_font(size)`, `Theme::body_font(size)`.
- `fonts::{install_fonts, SERIF, UI_STRONG, ICONS}` family names; `pub use egui_phosphor::regular as icons`.

- [ ] Tests: `wartime_is_brass_and_sharp` (accent r>g>b, `radius` ≤ 3), `slate_is_blue_and_rounder` (accent b>r, `radius` > wartime's), `text_contrast_is_readable` (WCAG ratio text/bg_panel ≥ 7, text_weak/bg_panel ≥ 4.5, accent_text/accent ≥ 4.5), `theme_names_round_trip`, `apply_stores_theme_for_widgets` (apply Slate on a fresh `Context`, `Theme::current` is Slate and `global_style().visuals.panel_fill == palette.bg_panel`), `fonts_install_without_panic` (install + run one frame).
- [ ] Implement; colours from the mockup (Wartime bg `#1f1d17`, panel `#26231b`, surface `#2f2b20`, border `#4a4433`, accent `#8a6d2f`/brass `#c9a75a`, text `#e6dcc3`; Slate bg `#15181d`, panel `#1b1e24`/`#22262d`, surface `#262a32`, accent `#2d6cdf`, text `#d7dbe2`).
- [ ] Commit.

### Task 2: MARCH highlighting

**Files:** Create `src/highlight.rs`. **Produces:** `pub enum TokenClass { Plain, Keyword, Ident, Type, Function, Attribute, String, Number, Comment, Punct }`, `pub fn classify(text: &str) -> Vec<(Range<usize>, TokenClass)>` (sorted, gap-free over the whole text), `pub fn layout_job(text, theme, font: FontId, diags: &[CodeDiagnostic]) -> LayoutJob` (diagnostic ranges underlined in error/warning colour).
- [ ] Tests: `classify_marks_keywords_strings_comments_numbers` (on `focus a { time = 35 days // x\n name: "Hi" }`), `classify_covers_every_byte_of_broken_code` (`"unterminated`, `}}}`, `paradox {`), `identifier_before_paren_is_function`, `ident_after_at_is_attribute`.
- [ ] Implement over `march_syntax::lexer::lex`; commit.

### Task 3: Sprite pipeline (logic)

**Files:** Create `src/sprites/{mod.rs,gfx.rs,dds.rs,lru.rs}`.
**Produces:** `gfx::parse_gfx(text) -> Vec<GfxSprite { name, texture_file, frames }>`; `dds::decode_dds(bytes) -> Result<DecodedImage { width, height, rgba }, String>`; `decode_image(bytes, ext)`; `Lru<K,V>::{new(cap), get, insert, len}`; `SpriteCache::{new, texture, placeholder, is_missing, refresh, sprite_count, resolve}`.
- [ ] Tests: `parse_gfx_reads_sprite_types_case_insensitively` (`SpriteType`/`spriteType`, `textureFile`/`texturefile`, `noOfFrames`, `frameAnimatedSpriteType`), `bgra8_round_trip` (march-assets encoder), `dxt1_decodes_endpoint_colours`, `dxt1_punch_through_alpha`, `dxt5_interpolates_alpha`, `dxt3_explicit_alpha`, `truncated_dds_is_an_error`, `unsupported_dx10_format_is_an_error`, `lru_evicts_least_recently_used`, `missing_sprite_uses_placeholder`, `mod_output_overrides_game_sprite`, `image_path_loads_directly`, `multi_frame_sprite_shows_first_frame`; ignored `real_game_goal_icons_decode`.
- [ ] Implement; index = game `interface/*.gfx` then `<root>/target/*/*/interface/*.gfx` (later wins); texture paths relative to the folder holding `interface/`; strings with `/` or an image extension are paths (project root first, then game). LRU capacity 512. Commit.

### Task 4: Widgets and toasts

**Files:** Create `src/widgets/{mod.rs,buttons.rs,inputs.rs,layout.rs,code.rs,dropdown.rs,anim.rs}`, `src/toasts.rs`.
**Produces (all in `widgets`):** `primary_button`, `secondary_button`, `danger_button`, `ghost_button`, `icon_button(ui, icon, tooltip)`, `toggle_icon_button`, `section_header(ui, icon, title)`, `Section::new(title).icon(..).default_open(..).show(ui, add)`, `field_row(ui, label, add) / field_row_help`, `text_input`, `number_input(ui, &mut f64, unit)`, `SearchDropdown::new(id, &mut Option<usize>, &[DropdownItem]).show(ui)`, `filter_items(items, query) -> Vec<usize>`, `CodeBox::new(&mut String).diagnostics(&[CodeDiagnostic]).rows(n).show(ui)`, `empty_state(ui, icon, title, body, action) -> bool`, `card(ui, selected, add) -> Response`, `list_row(ui, selected, icon, text) -> Response`, `badge(ui, text, Tone)`, `anim::{hover_t, lerp_color, fade}`; `Toasts::{info, error, success, warning, ui, len, prune(now)}`.
- [ ] Tests: `filter_items_ranks_prefix_then_substring_then_subsequence`, `filter_items_empty_query_keeps_all`, `toasts_expire_after_ttl`, `toast_alpha_fades_in_and_out`, `widgets_render_in_both_themes` (kittest headless, no GPU: build gallery, run frames in each theme).
- [ ] Implement; commit.

### Task 5: Gallery, example, screenshots

**Files:** Create `src/gallery.rs` (`#[doc(hidden)] pub mod gallery`: `GalleryState`, `show(ui, &mut state)`), `examples/widget_gallery.rs`, `tests/screenshots.rs` (ignored; kittest wgpu render → `target/studio-screens/gallery-{wartime,slate}.png`).
- [ ] Run harness, Read PNGs, iterate on polish; commit.
- [ ] `git merge main`, full test/clippy/fmt; commit.
