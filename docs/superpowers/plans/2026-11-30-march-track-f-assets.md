# Track F — Assets and Localisation Tooling Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A game-agnostic `march-assets` crate that turns `icons/*.png` into DDS + sprite (`.gfx`) definitions, `flags/*.png` into TGA flags at every configured size, and exchanges localisation with translators as CSV (export, import, missing/stale report).

**Architecture:** Pure functions over in-memory inputs (`SourceImage { path, file, bytes }`, `LocFile`) returning outputs plus `Vec<Diagnostic>`; everything game-specific (folders, sizes, sprite name patterns, extra sprite fields, TGA origin) arrives in an `AssetSpec` built by the game pack. Thin `fs` helpers read asset folders and write outputs for the build tool (track E).

**Tech Stack:** Rust 2024, `image` (PNG decode, resize; TGA decode in tests), `ddsfile` (DDS header), `csv`. Hand-written 18-byte TGA writer (origin control). FNV-1a 64 for source hashes.

**Spec:** `docs/superpowers/specs/2026-11-30-march-design.md` §10; contracts 03 §1/§5, 04 §4.

## Global Constraints

- `crates/march-assets/src/**` must not contain the string `hoi4` (any case) — `core_is_game_agnostic.rs`.
- Sprite names come from `march_project::naming::try_generated_name(mod_id, &NameOrigin::Own, parts)`.
- Diagnostic codes only in range E10xx/W10xx, registered in contract 04 §4 in the same change.
- Edit only: `crates/march-assets/**`, root `Cargo.toml`, contract 04 table (+ this plan).
- Deterministic output: inputs sorted by path; output order stable.
- Workspace gates: `cargo test --workspace`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Review Focus

- A corrupt / non-PNG file named `.png` → E1001 for that file, other files still processed (test in Task 2).
- CSV saved by Excel with `;` delimiter or CRLF inside cells → read correctly, CRLF normalised to LF (test in Task 5).
- CSV that is not UTF-8 (Excel "CSV" in Windows-1252) → E1005 with a help line, no panic (Task 5).
- Duplicate key rows in a CSV → E1006, first row wins (Task 5).
- Icon in a sub-folder no group claims and no root group → W1002, not silently dropped (Task 2).

---

### Task 1: Crate skeleton, shared types, DDS encoder

**Files:** Create `crates/march-assets/{Cargo.toml,src/lib.rs,src/dds.rs}`; modify root `Cargo.toml` (`image = { version = "0.25", default-features = false, features = ["png", "tga"] }`, `ddsfile = "0.5"/latest`, `csv = "1"`, `march-assets` path dep).

**Interfaces — produces:**
- `lib.rs`: `SourceImage { path: String, file: FileId, bytes: Vec<u8> }` (path relative to the asset folder, `/`-separated); `BinaryFile { path: String, bytes: Vec<u8> }` (relative to mod folder); `ScriptFile { path: String, nodes: Vec<PdxNode> }`; `pub mod codes` with `&'static str` constants.
- `dds.rs`: `enum DdsFormat { Bgra8 }` (`#[non_exhaustive]`); `fn encode_dds(img: &RgbaImage, format: DdsFormat) -> Vec<u8>`.

- [ ] Test `dds_header_fields`: 3×2 image → bytes[0..4] == `b"DDS "`, header size u32 at 4 == 124, pixel-format size at 76 == 32, flags at 80 has `DDPF_RGB|DDPF_ALPHAPIXELS` (0x41), bit count at 88 == 32, masks R 0x00FF0000 G 0x0000FF00 B 0x000000FF A 0xFF000000, height/width at 12/16, total len == 128 + 3*2*4.
- [ ] Test `dds_pixels_round_trip`: decode bytes after 128 as BGRA → equals input RGBA.
- [ ] Implement via `ddsfile::Dds::new_d3d` with `D3DFormat::A8R8G8B8`, no mipmaps; swizzle RGBA→BGRA.
- [ ] Commit.

### Task 2: Icons → DDS + `.gfx`

**Files:** Create `src/icons.rs`.

**Interfaces — produces:**
- `IconSpec { format: DdsFormat, groups: Vec<IconGroup> }`; `IconGroup { source_dir: String, texture_dir: String, sprites: Vec<SpriteTemplate> }`; `SpriteTemplate { gfx_file: String, name_pattern: String, extra: Vec<PdxNode> }`. Placeholders: `{mod_id}` in `texture_dir`/`gfx_file`; `{name}` in `name_pattern`; `{texture}`, `{name}`, `{sprite}` inside `extra` string/ident values.
- `IconSprite { source: String, file: FileId, key: String, name: String, texture: String, sprites: Vec<String> }` (`key` = path below group dir without extension, `name` = generated name).
- `IconOutput { textures: Vec<BinaryFile>, gfx: Vec<ScriptFile>, icons: Vec<IconSprite> }`.
- `fn build_icons(spec: &IconSpec, mod_id: &str, images: &[SourceImage]) -> (IconOutput, Vec<Diagnostic>)`.

Group = longest `source_dir` that is a directory prefix of the image path (`""` matches everything). Name parts = path components below the group dir + file stem. Texture path = `<texture_dir>/<name>.dds` (full generated name: unique by construction). Each `.gfx` file = one `spriteTypes = { spriteType = { name = "…" texturefile = "…" <extra…> } … }`.

- [ ] Tests: `gfx_snapshot` (exact text via `write_script`, two icons, one group with an extra node), `sprite_name_sanitises_liege` (`Liège.png` → `GFX_mymod__Liege`), `sprite_collision_is_e1002` (`Liège.png` + `Liege.png`, labels both files), `empty_name_is_e1003` (`日本.png`), `undecodable_png_is_e1001` (others still built), `unclaimed_folder_is_w1002`, `group_longest_prefix`.
- [ ] Implement; commit.

### Task 3: Flags → TGA

**Files:** Create `src/tga.rs`, `src/flags.rs`.

**Interfaces — produces:**
- `enum TgaOrigin { BottomLeft, TopLeft }`; `fn encode_tga(img: &RgbaImage, origin: TgaOrigin) -> Vec<u8>` (type 2, 32 bpp, descriptor `0x08 | (0x20 if TopLeft)`, BGRA).
- `FlagSpec { sizes: Vec<FlagSize>, origin: TgaOrigin, aspect_tolerance: f32 }`; `FlagSize { dir: String, width: u32, height: u32 }`.
- `FlagOutput { files: Vec<BinaryFile>, flags: Vec<String> }`; `fn build_flags(spec: &FlagSpec, images: &[SourceImage]) -> (FlagOutput, Vec<Diagnostic>)`.

Output name = file stem verbatim (must be `[A-Za-z0-9_]+`, else E1004). Resize with `imageops::resize(.., FilterType::Lanczos3)` to exact size. Aspect checked against the **first** size only (W1001 when `|src/target - 1| > tolerance`).

- [ ] Tests: `tga_header_bottom_left` (bytes 2 == 2, 12..16 w/h LE, 16 == 32, 17 == 0x08, first pixel row in file is the bottom row), `tga_decodes_with_image_crate` (both origins → same pixels), `flag_sizes` (three sizes, paths `dir/BEL_fascism.tga`, decoded dims), `aspect_warning_w1001` (100×100 source), `no_warning_for_matching_aspect`, `bad_flag_name_e1004`, `flag_collision_e1002` (`BEL.png` + `x/BEL.png`).
- [ ] Implement; commit.

### Task 4: Localisation table + CSV writer/reader

**Files:** Create `src/loc_csv.rs`.

**Interfaces — produces:**
- `LocTable { default_language: String, languages: Vec<String>, rows: Vec<LocRow> }`, `LocRow { key, source, translations: BTreeMap<String, Translation> }`, `Translation { text: String, source_hash: Option<String> }`.
- `fn source_hash(text: &str) -> String` (`"h"` + 16 hex of FNV-1a 64; the `h` stops spreadsheets reading it as a number).
- `fn write_csv(table: &LocTable) -> Vec<u8>` — BOM, header `key,<default>,<lang…>,<lang>_hash…`, CRLF records.
- `fn read_csv(bytes: &[u8], file: FileId) -> (LocTable, Vec<Diagnostic>)` — strips BOM, sniffs `,`/`;`/tab from the header line, normalises CRLF in cells, missing hash columns → `None`, empty translation cells → absent.

- [ ] Tests: round trip with `a, "b"`, multi-line text, `Liège`, `日本`; BOM present on write, read with and without BOM; semicolon CSV; CRLF in cell; non-UTF-8 → E1005; missing `key` header → E1005; duplicate key → E1006.
- [ ] Implement; commit.

### Task 5: Export, import (merge), LocFiles, report

**Files:** Create `src/loc.rs` (re-exports `loc_csv`).

**Interfaces — produces:**
- `fn export(source: &LocFile, store: Option<&LocTable>, languages: &[String]) -> LocTable` — rows in source order, source column = current text, translations+hashes kept from store, store rows for removed keys dropped, languages = configured ∪ store.
- `fn import(store: Option<&LocTable>, incoming: &LocTable) -> LocTable` — per cell: text changed vs store, or hash empty/`None` → hash = `source_hash(incoming row source)`; else incoming hash.
- `fn to_loc_files(table: &LocTable, source: &LocFile, fallback: Fallback) -> Vec<LocFile>` (`Fallback::{Source, Omit}`), one per non-default language, keys in source order.
- `TranslationReport { languages: Vec<LanguageReport>, obsolete: Vec<String> }`, `LanguageReport { language, total, translated, missing: Vec<String>, stale: Vec<String> }`; `fn report(table, source, languages) -> TranslationReport`; `TranslationReport::to_diagnostics(span) -> Vec<Diagnostic>` (W1003 missing, W1004 stale, W1005 obsolete; one per language).

Stale = `Some(hash) != source_hash(current source)`; `None` hash = trusted.

- [ ] Tests: `export_keeps_translations_and_hashes`, `import_changed_cell_gets_new_hash`, `import_cleared_hash_confirms`, `report_missing_and_stale`, `to_loc_files_fallback`, full round trip export→CSV→edit→read→import→to_loc_files.
- [ ] Implement; commit.

### Task 6: File helpers, crate docs, codes table, gates

**Files:** Create `src/fs.rs`; modify `src/lib.rs` docs; `docs/contracts/04-core-interfaces.md`.

- `fn read_image_dir(dir: &Path, file_id: impl FnMut(&Path) -> FileId) -> io::Result<(Vec<SourceImage>, Vec<Diagnostic>)>` (missing dir → empty; non-`.png` → W1002), `fn write_binary_files(mod_dir, &[BinaryFile])`, `fn write_script_files(mod_dir, &[ScriptFile])`, `fn read_csv_file(path, file)`, `fn write_csv_file(path, table)`.
- [ ] Test with a temp dir under `target/` (`std::env::temp_dir` + unique name).
- [ ] Register E1001–E1006, W1001–W1005 in contract 04.
- [ ] Run all three gates; commit.
