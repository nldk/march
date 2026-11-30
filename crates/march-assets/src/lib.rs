//! Assets and localisation tooling (spec §10, contract 3 §1).
//!
//! Everything here is game-agnostic: sizes, folders, sprite name patterns
//! and file formats come in through [`AssetSpec`], which the game pack
//! builds. All main functions are pure (bytes in, bytes/nodes out, plus
//! diagnostics); [`fs`] has thin helpers to read asset folders and write
//! results.
//!
//! # Icons (`icons/`)
//!
//! [`icons::build_icons`]`(spec, mod_id, images)` → [`icons::IconOutput`]:
//! one `.dds` texture per PNG ([`dds::encode_dds`]), `.gfx` sprite files as
//! [`ScriptFile`]s (`spriteTypes = { spriteType = { name = "…" texturefile =
//! "…" } }`), and an [`icons::IconSprite`] per icon so other stages can
//! resolve icon references (`key` = path below the group folder without
//! extension) and check they exist. Names: `<mod_id>__<path parts>` via
//! `march_project::naming` (`Liège.png` → `GFX_<mod_id>__Liege` with
//! pattern `GFX_{name}`). Icon kinds (e.g. a `focus/` folder whose sprites
//! go to their own `.gfx` file, with an extra highlighted sprite) are
//! [`icons::IconGroup`]s.
//!
//! # Flags (`flags/`)
//!
//! [`flags::build_flags`]`(spec, images)` → [`flags::FlagOutput`]: per PNG
//! (`BEL.png`, `BEL_fascism.png`) one uncompressed 32-bit TGA per
//! [`flags::FlagSize`] at `<dir>/<stem>.tga`, origin per
//! [`tga::TgaOrigin`]; W1001 when the aspect ratio differs from the first
//! size.
//!
//! # Localisation (`loc/`)
//!
//! The translation table [`loc_csv::LocTable`] (key, source text, one column
//! per language, one `<language>_hash` column per language) is stored as
//! CSV ([`loc_csv::write_csv`] / [`loc_csv::read_csv`]). Workflow:
//!
//! 1. [`loc::export`]`(source, store, languages)` refreshes the table from
//!    the compiler's default-language [`march_pdx::LocFile`]; write it and
//!    send it to translators.
//! 2. [`loc::import`]`(store, incoming)` merges a returned file, recording
//!    for each changed translation which source text it was made for.
//! 3. [`loc::to_loc_files`] gives one `LocFile` per other language for the
//!    build; [`loc::report`] lists missing, stale (source changed since
//!    translation) and obsolete keys, [`loc::TranslationReport::to_diagnostics`]
//!    turns that into W1003/W1004/W1005.
//!
//! # Diagnostics
//!
//! See [`codes`]. Asset diagnostics point at `Span::new(file, 0, 0)` of the
//! asset file; CSV diagnostics at the byte offset of the offending row.

pub mod dds;
pub mod flags;
pub mod fs;
pub mod icons;
pub mod loc;
pub mod loc_csv;
pub mod tga;

use march_diagnostics::{Diagnostic, FileId, Span};
use march_pdx::PdxNode;

/// Everything game-specific about assets, provided by the game pack.
#[derive(Debug, Clone, PartialEq)]
pub struct AssetSpec {
    pub icons: icons::IconSpec,
    pub flags: flags::FlagSpec,
}

/// Diagnostic codes of this crate (registered in contract 4 §4).
pub mod codes {
    /// An image file could not be decoded as PNG.
    pub const UNDECODABLE_IMAGE: &str = "E1001";
    /// Two asset files produce the same sprite, texture or flag name.
    pub const NAME_COLLISION: &str = "E1002";
    /// An asset file name has nothing left after sanitising.
    pub const EMPTY_NAME: &str = "E1003";
    /// A flag file name contains characters outside `[A-Za-z0-9_]`.
    pub const BAD_FLAG_NAME: &str = "E1004";
    /// A localisation CSV is malformed (encoding, header, syntax).
    pub const MALFORMED_CSV: &str = "E1005";
    /// A key appears twice in a localisation CSV.
    pub const DUPLICATE_CSV_KEY: &str = "E1006";
    /// A flag image's aspect ratio differs from the target size.
    pub const FLAG_ASPECT: &str = "W1001";
    /// A file in an asset folder is ignored (not a PNG, or no icon group
    /// covers its folder).
    pub const IGNORED_ASSET: &str = "W1002";
    /// Translations are missing for a language.
    pub const MISSING_TRANSLATIONS: &str = "W1003";
    /// Translations were made for an older source text.
    pub const STALE_TRANSLATIONS: &str = "W1004";
    /// The translation table has keys the source no longer has.
    pub const OBSOLETE_TRANSLATIONS: &str = "W1005";
}

/// Asset files are not source text; diagnostics point at the file start.
pub(crate) fn file_span(file: FileId) -> Span {
    Span::new(file, 0, 0)
}

/// Decodes a PNG, or reports E1001.
pub(crate) fn decode_png(image: &SourceImage) -> Result<image::RgbaImage, Diagnostic> {
    image::load_from_memory_with_format(&image.bytes, image::ImageFormat::Png)
        .map(|img| img.into_rgba8())
        .map_err(|e| {
            Diagnostic::error(
                codes::UNDECODABLE_IMAGE,
                format!("`{}` is not a readable PNG image: {e}", image.path),
                file_span(image.file),
            )
        })
}

/// Detects two asset files producing the same output name (E1002).
#[derive(Default)]
pub(crate) struct NameClaims {
    claimed: std::collections::HashMap<String, (FileId, String)>,
}

impl NameClaims {
    /// Checks all names first and claims them only if none is taken, so a
    /// rejected file leaves no partial claims behind.
    pub fn claim(&mut self, names: &[&str], image: &SourceImage) -> Result<(), Diagnostic> {
        for name in names {
            if let Some((first_file, first_path)) = self.claimed.get(*name) {
                return Err(Diagnostic::error(
                    codes::NAME_COLLISION,
                    format!("`{}` and `{first_path}` both produce `{name}`", image.path),
                    file_span(image.file),
                )
                .with_label(file_span(*first_file), "first produced by this file")
                .with_help("rename one of the files"));
            }
        }
        for name in names {
            self.claimed
                .insert((*name).to_owned(), (image.file, image.path.clone()));
        }
        Ok(())
    }
}

/// Images sorted by path, so output and diagnostics are deterministic.
pub(crate) fn sorted(images: &[SourceImage]) -> Vec<&SourceImage> {
    let mut sorted: Vec<_> = images.iter().collect();
    sorted.sort_by(|a, b| a.path.cmp(&b.path));
    sorted
}

#[cfg(test)]
pub(crate) mod test_util {
    use image::{ImageFormat, Rgba, RgbaImage};
    use std::io::Cursor;

    pub fn png(width: u32, height: u32) -> Vec<u8> {
        let img = RgbaImage::from_fn(width, height, |x, y| {
            Rgba([(x * 37) as u8, (y * 59) as u8, ((x + y) * 13) as u8, 255])
        });
        let mut out = Vec::new();
        img.write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
            .unwrap();
        out
    }
}

/// An image read from a project asset folder (`icons/`, `flags/`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceImage {
    /// Relative to the asset folder, `/`-separated: `focus/industry.png`.
    pub path: String,
    /// Used for diagnostic spans (`Span::new(file, 0, 0)`).
    pub file: FileId,
    pub bytes: Vec<u8>,
}

/// A binary output file, relative to the mod folder, `/`-separated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinaryFile {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// A Paradox script output file, relative to the mod folder, `/`-separated.
/// Write it with [`march_pdx::write_script`].
#[derive(Debug, Clone, PartialEq)]
pub struct ScriptFile {
    pub path: String,
    pub nodes: Vec<PdxNode>,
}
